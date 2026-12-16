use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;
use wx_rust_common::error::{WxErrorException, WxRuntimeError};

use super::wx_pay_notify_utils::{NotifyV3Result, parse_notify_v3_result};
use crate::bean::notify::SignatureHeader;

type Events = HashMap<(String, String), Arc<Mutex<Option<Instant>>>>;

fn rejected(message: &str) -> WxErrorException {
    WxErrorException::Runtime(WxRuntimeError::new(message.to_owned()))
}

/// 直连商户 V3 通知的进程内幂等保护，实例需在请求之间共享。
/// 对应 Java: BaseWxPayServiceImpl#baseParseOrderNotifyV3Result，增加可选的业务去重。
/// 多实例或重启后的幂等性仍需业务数据库唯一约束和事务保障。
pub struct WxPayNotifyGuard {
    ttl: Duration,
    capacity: usize,
    events: Mutex<Events>,
}

impl WxPayNotifyGuard {
    /// 传入成功记录的保留时长和最大记录数，任一为零时返回错误。
    pub fn new(ttl: Duration, capacity: usize) -> Result<Self, WxErrorException> {
        if ttl.is_zero() || capacity == 0 {
            return Err(rejected("通知保留时长和容量必须大于零"));
        }
        Ok(Self {
            ttl,
            capacity,
            events: Mutex::new(HashMap::new()),
        })
    }

    /// 使用平台验签函数、原始报文、完整签名头和 APIv3 密钥验证并解密通知。
    /// merchant 必须匹配解密后的 mchid。verify 应按序列号选择可信平台公钥。
    /// apply 成功时返回 true，已完成的重复事件返回 false。并发处理中、容量耗尽
    /// 或业务失败均返回错误，调用方不应确认成功。业务失败后可重试。
    pub fn process(
        &self,
        merchant: &str,
        body: &str,
        header: &SignatureHeader,
        key: &str,
        verify: impl Fn(&str, &[u8], &str) -> bool,
        apply: impl FnOnce(&NotifyV3Result<Value>) -> Result<(), WxErrorException>,
    ) -> Result<bool, WxErrorException> {
        if merchant.trim().is_empty()
            || [
                &header.serial,
                &header.time_stamp,
                &header.nonce,
                &header.signature,
            ]
            .iter()
            .any(|part| part.as_deref().is_none_or(|s| s.trim().is_empty()))
        {
            return Err(rejected("缺少商户或验签信息"));
        }
        let event = parse_notify_v3_result::<Value>(body, Some(header), key, verify)?;
        if event.result.get("mchid").and_then(Value::as_str) != Some(merchant) {
            return Err(rejected("通知商户不匹配"));
        }
        let id = event
            .raw_data
            .id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| rejected("缺少通知 ID"))?;
        self.once(merchant, id, || apply(&event))
    }

    fn once(
        &self,
        merchant: &str,
        id: &str,
        apply: impl FnOnce() -> Result<(), WxErrorException>,
    ) -> Result<bool, WxErrorException> {
        let key = (merchant.to_owned(), id.to_owned());
        let entry = {
            let mut events = self.events.lock().map_err(|_| rejected("通知索引不可用"))?;
            if events.len() >= self.capacity && !events.contains_key(&key) {
                // 持有者尚未开始业务操作时也不能移除。只清理空闲且已失败或过期的记录。
                events.retain(|_, state| {
                    Arc::strong_count(state) > 1
                        || state
                            .try_lock()
                            .map_or(true, |done| done.is_some_and(|t| t.elapsed() < self.ttl))
                });
                if events.len() >= self.capacity {
                    return Err(rejected("通知记录已满"));
                }
            }
            Arc::clone(events.entry(key).or_default())
        };
        // 业务处理期间不持有全局锁。并发重复请求不得早于首个事务确认成功。
        let mut done = entry
            .try_lock()
            .map_err(|_| rejected("通知处理中或上次处理异常"))?;
        if done.is_some_and(|time| time.elapsed() < self.ttl) {
            return Ok(false);
        }
        // 回调异常展开前先释放事件锁，避免永久占用容量。原始 panic 继续向上传播。
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(apply)) {
            Ok(result) => result?,
            Err(payload) => {
                drop(done);
                std::panic::resume_unwind(payload);
            }
        }
        *done = Some(Instant::now());
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, WxPayNotifyGuard};

    #[test]
    fn panic_does_not_block_another_merchant() {
        let guard = WxPayNotifyGuard::new(Duration::from_secs(60), 1).unwrap();
        let result =
            std::panic::catch_unwind(|| guard.once("a", "id", || panic!("handler crashed")));
        assert!(result.is_err());
        assert!(guard.once("b", "id", || Ok(())).unwrap());
    }

    #[test]
    fn merchant_scope_in_flight_and_capacity() {
        let guard = WxPayNotifyGuard::new(Duration::from_secs(90), 2).unwrap();
        assert!(
            guard
                .once("a", "id", || {
                    assert!(
                        guard
                            .once("a", "id", || panic!("concurrent duplicate"))
                            .is_err()
                    );
                    assert!(guard.once("b", "id", || Ok(())).unwrap());
                    assert!(guard.once("c", "id", || panic!("over capacity")).is_err());
                    Ok(())
                })
                .unwrap()
        );
        assert!(!guard.once("a", "id", || panic!("duplicate")).unwrap());
        assert!(
            guard
                .once("c", "id", || panic!("evicted unexpired event"))
                .is_err()
        );
    }
}
