//! 对应 Java WxCpDefaultConfigImpl 的企业与凭证通道隔离。
use wx_rust_common::config::WxConfigStorage;
use wx_rust_cp::config::{WxCpConfigStorage, r#impl::WxCpDefaultConfig};

#[test]
fn expire_one_channel_does_not_invalidate_another_corp_or_channel() {
    let a = WxCpDefaultConfig::new("a", "fixture");
    let b = WxCpDefaultConfig::new("b", "fixture");
    for (config, prefix) in [(&a, "a"), (&b, "b")] {
        config.update_access_token(&format!("{prefix}-app"), 7200);
        config.update_contact_access_token(&format!("{prefix}-contact"), 7200);
        config.update_msg_audit_access_token(&format!("{prefix}-audit"), 7200);
    }
    a.expire_contact_access_token();
    b.expire_msg_audit_access_token();
    assert!(a.is_contact_access_token_expired());
    assert!(b.is_msg_audit_access_token_expired());
    assert!(!a.is_msg_audit_access_token_expired());
    assert!(!b.is_contact_access_token_expired());
    assert_eq!(a.msg_audit_access_token().as_deref(), Some("a-audit"));
    assert_eq!(b.contact_access_token().as_deref(), Some("b-contact"));
    assert_eq!(a.access_token().as_deref(), Some("a-app"));
    assert_eq!(b.access_token().as_deref(), Some("b-app"));
}
