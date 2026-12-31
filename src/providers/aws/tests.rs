use super::{
    InstanceInfo,
    resources::{FOLDERS, table},
};
use crate::{
    core::{Cell, FilterKind},
    i18n,
};

#[test]
fn profile_settings_use_the_name_without_the_region() {
    use crate::core::Provider;
    for region in ["eu-west-1", "us-east-1"] {
        let label = format!("prod ({region})");
        let aws = super::Aws([(label.clone(), ("prod".into(), region.into()))].into());
        assert_eq!(aws.profile_name(&label), "prod");
    }
}

#[test]
fn only_instances_are_listed_and_rows_are_read_only() {
    let [folder] = FOLDERS else { panic!() };
    assert_eq!(folder.label, i18n::EC2);
    assert!(folder.overview.is_none());
    let [kind] = folder.kinds else { panic!() };
    assert_eq!(kind.label, i18n::INSTANCES);
    assert!(!kind.namespaced);
    let instance = |id: &str| InstanceInfo {
        id: Some(id.into()),
        name: Some("worker".into()),
        state: Some("stopped".into()),
        ..Default::default()
    };
    let list = table(vec![
        InstanceInfo::default(),
        instance("i-2"),
        instance("i-1"),
    ]);
    assert_eq!(list.columns.len(), 6);
    assert_eq!(list.columns[5].1, FilterKind::Ip);
    assert!(
        list.rows
            .iter()
            .all(|r| r.cells.len() == 6 && !r.has_details())
    );
    assert!(matches!(&list.rows[0].cells[1],Cell::Value(id) if id=="i-1"));
    assert!(matches!(list.rows[0].cells[2], Cell::Label(i18n::STOPPED)));
    assert!(matches!(&list.rows[0].cells[5],Cell::Value(ip) if ip=="—"));
    assert!(matches!(list.rows[2].cells[2], Cell::Label(i18n::UNKNOWN)));
    assert!(table(vec![]).rows.is_empty());
}
