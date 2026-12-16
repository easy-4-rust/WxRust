//! 固定 Java 版本生成的跨模块样本。Store 使用独立的 4.8.6.B 基线。
use serde_json::Value;
use std::collections::BTreeSet;

fn execute(module: &str, input: Value) -> Value {
    let text = input.to_string();
    macro_rules! roundtrip {
        ($ty:ty) => {
            serde_json::to_value(serde_json::from_value::<$ty>(input).unwrap()).unwrap()
        };
    }
    macro_rules! parsed {
        ($ty:ty) => {
            serde_json::to_value(<$ty>::from_json(&text).unwrap()).unwrap()
        };
    }
    match module {
        "pay" => roundtrip!(wx_rust_pay::bean::WxPayOrderQueryV3Request),
        "cp" => parsed!(wx_rust_cp::bean::WxCpChatDatas),
        "mp" => parsed!(wx_rust_mp::bean::tag::WxUserTag),
        "miniapp" => parsed!(wx_rust_miniapp::bean::WxMaExpressPrinter),
        "open" => parsed!(wx_rust_open::bean::WxOpenComponentAccessToken),
        "channel" => roundtrip!(wx_rust_channel::bean::OrderIdParam),
        "store" => roundtrip!(wx_rust_store::bean::OrderIdParam),
        "aispeech" => parsed!(wx_rust_aispeech::bean::dialog::AispeechApiResponse<Value>),
        "qidian" => parsed!(wx_rust_qidian::bean::dial::IVRDialResponse),
        other => panic!("unknown module {other}"),
    }
}

#[test]
fn replay_pinned_module_contracts() {
    let inputs = include_str!("../../../tools/compat/module-inputs.jsonl");
    let expected = include_str!("../../../tools/compat/module-golden.jsonl");
    assert_eq!(inputs.lines().count(), expected.lines().count());
    let mut ids = BTreeSet::new();
    let mut modules = BTreeSet::new();
    for (source, answer) in inputs.lines().zip(expected.lines()) {
        let row: Value = serde_json::from_str(source).unwrap();
        let golden: Value = serde_json::from_str(answer).unwrap();
        let id = row["id"].as_str().unwrap();
        assert!(ids.insert(id.to_owned()));
        assert_eq!(id, golden["id"]);
        let module = row["module"].as_str().unwrap();
        modules.insert(module.to_owned());
        assert_eq!(
            execute(module, row["input"].clone()),
            golden["expected"],
            "{id}"
        );
    }
    assert_eq!(modules.len(), 9);
    assert_eq!(ids.len(), 19);
}
