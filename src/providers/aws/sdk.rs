use super::{InstanceInfo, log};
use crate::{
    core::{ConnectionRequests, Result},
    i18n::{self, Text},
};
use aws_config::{
    BehaviorVersion, profile::ProfileFileCredentialsProvider, provider_config::ProviderConfig,
};
use aws_sdk_ec2::{
    Client,
    config::{Region, timeout::TimeoutConfig},
    error::{ProvideErrorMetadata, SdkError},
    operation::describe_instances::DescribeInstancesError,
    types::Instance,
};
use aws_types::os_shim_internal::{Env, Fs};
use std::time::Duration;

pub(super) async fn profiles() -> Result<Vec<(String, String)>> {
    log::event(format!(
        "discovery.start config={:?} credentials={:?}",
        log::source("AWS_CONFIG_FILE", "~/.aws/config"),
        log::source("AWS_SHARED_CREDENTIALS_FILE", "~/.aws/credentials")
    ));
    let profiles = aws_config::profile::load(&Fs::real(), &Env::real(), &Default::default(), None)
        .await
        .map_err(|_| {
            log::event("discovery.failed category=config".into());
            i18n::AWS_CONFIG
        })?;
    Ok(select_profiles(&profiles))
}

fn select_profiles(profiles: &aws_config::profile::ProfileSet) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut skipped = 0;
    for name in profiles.profiles() {
        match profiles
            .get_profile(name)
            .and_then(|p| p.get("region"))
            .map(str::trim)
        {
            Some(region) if !region.is_empty() => found.push((name.to_owned(), region.to_owned())),
            _ => skipped += 1,
        }
    }
    log::event(format!(
        "discovery.done profiles={} usable={} skipped_no_region={skipped}",
        found.len() + skipped,
        found.len()
    ));
    found
}

pub(super) struct Ec2 {
    client: Client,
    requests: ConnectionRequests,
}

impl Ec2 {
    pub(super) async fn connect(name: &str, region: &str, requests: ConnectionRequests) -> Self {
        log::event(format!("client.start profile={name:?} region={region:?}"));
        let config = Self::config(name, region, Default::default()).load().await;
        let client = Client::new(&config);
        log::event(format!("client.ready connection={:?}", requests.name));
        Self { client, requests }
    }

    fn config(
        name: &str,
        region: &str,
        files: aws_runtime::env_config::file::EnvConfigFiles,
    ) -> aws_config::ConfigLoader {
        let region = Region::new(region.to_owned());
        let provider = ProviderConfig::without_region().with_region(Some(region.clone()));
        // A profile name alone still lets ambient credentials override the selected account.
        let credentials = ProfileFileCredentialsProvider::builder()
            .configure(&provider)
            .profile_files(files.clone())
            .profile_name(name)
            .build();
        aws_config::defaults(BehaviorVersion::latest())
            .profile_files(files)
            .profile_name(name)
            .region(region)
            .credentials_provider(credentials)
            .timeout_config(
                TimeoutConfig::builder()
                    .connect_timeout(Duration::from_secs(10))
                    .operation_timeout(Duration::from_secs(30))
                    .build(),
            )
    }

    pub(super) async fn instances(&self) -> Result<Vec<InstanceInfo>> {
        let log = |message: String| {
            log::event(format!(
                "ec2.DescribeInstances.{message} connection={:?}",
                self.requests.name
            ))
        };
        log("start".into());
        let mut instances = Vec::new();
        let mut token = None;
        for page in 1.. {
            let call = self
                .client
                .describe_instances()
                .max_results(500)
                .set_next_token(token.clone());
            let response = self
                .requests
                .track("EC2 DescribeInstances", call.send())
                .await
                .map_err(|error| {
                    let (category, text) = api_error(&error);
                    log(format!("failed page={page} category={category}"));
                    text
                })?;
            let start = instances.len();
            for reservation in response.reservations() {
                instances.extend(reservation.instances().iter().map(instance_info));
            }
            log(format!(
                "page page={page} count={}",
                instances.len() - start
            ));
            let Some(next) = response.next_token.filter(|s| !s.is_empty()) else {
                break;
            };
            if token.as_ref() == Some(&next) {
                log(format!("failed page={page} category=pagination"));
                return Err(i18n::EC2_ERROR);
            }
            token = Some(next);
        }
        log(format!("done total={}", instances.len()));
        Ok(instances)
    }
}

fn instance_info(i: &Instance) -> InstanceInfo {
    InstanceInfo {
        name: i
            .tags()
            .iter()
            .find(|t| t.key() == Some("Name"))
            .and_then(|t| t.value())
            .map(str::to_owned),
        id: i.instance_id().map(str::to_owned),
        state: i
            .state()
            .and_then(|s| s.name())
            .map(|s| s.as_str().to_owned()),
        instance_type: i.instance_type().map(|t| t.as_str().to_owned()),
        private_ip: i.private_ip_address().map(str::to_owned),
        public_ip: i.public_ip_address().map(str::to_owned),
    }
}

fn api_error(error: &SdkError<DescribeInstancesError>) -> (&'static str, Text) {
    // Credential resolution can fail inside the SDK's dispatch layer before any HTTP request.
    let mut cause = std::error::Error::source(error);
    while let Some(err) = cause {
        if err.is::<aws_credential_types::provider::error::CredentialsError>() {
            return ("credentials", i18n::AWS_AUTH);
        }
        cause = err.source();
    }
    match error {
        SdkError::TimeoutError(_) => ("timeout", i18n::AWS_TIMEOUT),
        SdkError::DispatchFailure(e) if e.is_timeout() => ("timeout", i18n::AWS_TIMEOUT),
        SdkError::DispatchFailure(_) => ("network", i18n::AWS_NETWORK),
        SdkError::ConstructionFailure(_) => ("credentials", i18n::AWS_AUTH),
        _ => match error.as_service_error().and_then(|e| e.code()) {
            Some("UnauthorizedOperation" | "AccessDenied" | "AccessDeniedException") => {
                ("forbidden", i18n::FORBIDDEN)
            }
            Some(
                "AuthFailure"
                | "ExpiredToken"
                | "ExpiredTokenException"
                | "InvalidClientTokenId"
                | "RequestExpired",
            ) => ("credentials", i18n::AWS_AUTH),
            _ => ("api", i18n::EC2_ERROR),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::RequestTracker;
    use aws_runtime::env_config::file::{EnvConfigFileKind, EnvConfigFiles};
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
    };

    fn serve(listener: TcpListener, responses: Vec<(u16, String)>) {
        for (page, (code, body)) in responses.into_iter().enumerate() {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut length = 0;
            let mut signed = false;
            for line in reader.by_ref().lines() {
                let line = line.unwrap().to_ascii_lowercase();
                if line.is_empty() {
                    break;
                }
                if let Some(size) = line.strip_prefix("content-length: ") {
                    length = size.parse().unwrap();
                }
                if line.starts_with("authorization:") {
                    signed =
                        line.contains("credential=selected/") && line.contains("/eu-west-1/ec2/");
                }
            }
            assert!(signed);
            let mut bytes = vec![0; length];
            reader.read_exact(&mut bytes).unwrap();
            let query = String::from_utf8(bytes).unwrap();
            assert!(query.contains("Action=DescribeInstances"));
            assert_eq!(query.contains("NextToken=privateToken"), page == 1);
            write!(socket,"HTTP/1.1 {code} Response\r\nContent-Type: text/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
    }

    #[test]
    fn selected_profile_and_all_pages_or_error() {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let files = EnvConfigFiles::builder().with_contents(EnvConfigFileKind::Config,
                "[default]\nregion=us-east-1\naws_access_key_id=other\naws_secret_access_key=test\n\
                 [profile reader]\nregion=eu-west-1\naws_access_key_id=selected\naws_secret_access_key=test\n\
                 [profile skip]\nsso_region=us-east-1\n").build();
            let profiles = aws_config::profile::load(&Fs::real(),&Env::real(),&files,None).await.unwrap();
            let mut pairs = select_profiles(&profiles);
            pairs.sort();
            assert_eq!(pairs,vec![("default".into(),"us-east-1".into()),("reader".into(),"eu-west-1".into())]);
            let first = "<DescribeInstancesResponse><reservationSet><item><instancesSet><item><instanceId>i-a</instanceId><tagSet><item><key>Name</key><value>web</value></item></tagSet></item></instancesSet></item><item><instancesSet><item><instanceId>i-b</instanceId></item></instancesSet></item></reservationSet><nextToken>privateToken</nextToken></DescribeInstancesResponse>";
            let last = "<DescribeInstancesResponse><reservationSet><item><instancesSet><item><instanceId>i-c</instanceId></item></instancesSet></item></reservationSet></DescribeInstancesResponse>";
            let denied = "<Response><Errors><Error><Code>UnauthorizedOperation</Code><Message>private error</Message></Error></Errors></Response>";
            let invalid = Ec2::config("skip","eu-west-1",files.clone())
                .endpoint_url("http://127.0.0.1:1").load().await;
            let ec2 = Ec2 {client: Client::new(&invalid),requests:RequestTracker::default().for_connection("aws","skip")};
            assert!(matches!(ec2.instances().await, Err(i18n::AWS_AUTH)));
            for (status,body) in [(200,last),(403,denied)] {
                let listener = TcpListener::bind("127.0.0.1:0").unwrap();
                let endpoint = format!("http://{}", listener.local_addr().unwrap());
                let server = std::thread::spawn(move || serve(listener,vec![(200,first.into()),(status,body.into())]));
                let config = Ec2::config("reader","eu-west-1",files.clone()).endpoint_url(endpoint).load().await;
                let tracker = RequestTracker::default();
                let ec2 = Ec2 {client: Client::new(&config),requests:tracker.for_connection("aws","reader (eu-west-1)")};
                let result = ec2.instances().await;
                if status==200 {
                    let rows = result.unwrap();
                    assert_eq!(rows.len(),3);
                    assert_eq!(rows[0].name.as_deref(),Some("web"));
                    assert_eq!(rows[2].id.as_deref(),Some("i-c"));
                } else {
                    assert!(matches!(result,Err(i18n::FORBIDDEN)));
                }
                server.join().unwrap();
                assert_eq!(tracker.traffic().values().next().unwrap().completed,2);
            }
        });
    }
}
