use omsi_launcher_api::{Platform, call, call_bytes};
use serde_json::{Value, json};
use std::time::Duration;

struct Echo;
impl Platform for Echo {
    fn emit(&self, _: &str, _: Value) {}
    fn launched(&self) {}
    fn renderer(&self, req: Value, _: Duration) -> Result<(Value, Vec<u8>), String> {
        Ok((Value::Null, req.to_string().into_bytes()))
    }
}

#[test]
fn route_map_asks_the_same_in_both_calls() {
    let args =
        json!({ "map": "m", "date": "1989-05-30", "trip": "", "surface": false, "network": true });
    let asked = call("route_map", &args, &Echo).unwrap();
    assert_eq!(asked["network"], true);
    let bytes = call_bytes("route_map", &args, &Echo).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), asked);
}
