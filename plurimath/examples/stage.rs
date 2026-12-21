fn main() {
    for s in std::env::args().skip(1) {
        println!(
            "{}",
            serde_json::json!({"input":s,"result":plurimath::stage_tree(&s)})
        );
    }
}
