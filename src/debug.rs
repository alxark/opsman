use std::{
    error::Error,
    ffi::OsString,
    fmt,
    io::{self, Write},
    sync::LazyLock,
};

fn requested(args: impl Iterator<Item = OsString>) -> bool {
    args.take_while(|arg| arg != "--")
        .any(|arg| arg == "--debug")
}

pub static ENABLED: LazyLock<bool> = LazyLock::new(|| requested(std::env::args_os().skip(1)));

pub fn log(message: fmt::Arguments<'_>) {
    if *ENABLED {
        let _ = writeln!(
            io::stderr().lock(),
            "{} [opsman] {message}",
            jiff::Timestamp::now()
        );
    }
}

// SDK messages may contain credentials, request URLs, response bodies or log data.
pub struct Cause<'a>(pub &'a (dyn Error + 'static));

impl fmt::Display for Cause<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut cause = Some(self.0);
        for depth in 0..8 {
            let Some(error) = cause else { break };
            if depth > 0 {
                f.write_str(" -> ")?;
            }
            cause = error.source();
            if let Some(io) = error.downcast_ref::<io::Error>() {
                write!(f, "io={:?}", io.kind())?;
                if let Some(code) = io.raw_os_error() {
                    write!(f, " errno={code}")?;
                }
                if let Some(inner) = io.get_ref() {
                    cause = Some(inner);
                }
            } else if let Some(kube) = error.downcast_ref::<kube::Error>() {
                match kube {
                    kube::Error::Api(status) => return write!(f, "http_status={}", status.code),
                    kube::Error::HyperError(e) => {
                        cause = e.source();
                        let kind = if e.is_timeout() {
                            "timeout"
                        } else if e.is_incomplete_message() {
                            "incomplete_message"
                        } else if e.is_closed() {
                            "closed"
                        } else if e.is_canceled() {
                            "cancelled"
                        } else if e.is_parse() {
                            "parse"
                        } else if e.is_body_write_aborted() {
                            "body_write_aborted"
                        } else {
                            "transport"
                        };
                        write!(f, "hyper={kind}")?;
                    }
                    kube::Error::Service(_) => f.write_str("service")?,
                    kube::Error::Auth(_) => f.write_str("authentication")?,
                    kube::Error::RustlsTls(_) => f.write_str("tls")?,
                    kube::Error::SerdeError(e) => {
                        return write!(f, "decode line={} column={}", e.line(), e.column());
                    }
                    kube::Error::BuildRequest(_) => f.write_str("build_request")?,
                    kube::Error::HttpError(_) => f.write_str("http")?,
                    kube::Error::ReadEvents(_) => f.write_str("read_events")?,
                    _ => f.write_str("kubernetes")?,
                }
            } else {
                f.write_str("other")?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_is_explicit_and_never_dumps_error_payloads() {
        assert!(requested(["--debug"].into_iter().map(Into::into)));
        assert!(!requested(
            ["--debug=false", "--", "--debug"]
                .into_iter()
                .map(Into::into)
        ));
        let inner = io::Error::new(
            io::ErrorKind::ConnectionReset,
            "Authorization: Bearer private",
        );
        let cause = Cause(&io::Error::other(inner)).to_string();
        assert!(cause.contains("ConnectionReset"));
        assert!(!cause.contains("private"));
        let status = kube::core::Status::failure("sensitive response", "untrusted").with_code(403);
        assert_eq!(
            Cause(&kube::Error::Api(Box::new(status))).to_string(),
            "http_status=403"
        );
    }
}
