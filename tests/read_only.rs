//! The promise to the people who run this: nothing is written to the controller, and nothing goes out.

use std::fs;

#[test]
fn the_code_neither_writes_to_a_device_nor_uses_the_network() {
    let forbidden = [
        ".write(",
        "send_feature_report",
        "get_feature_report",
        "send_output_report",
        "get_input_report",
        "get_serial_number",
        "serial_number(",
        "XInputSetState",
        "std::net",
        "TcpStream",
        "UdpSocket",
    ];
    for file in fs::read_dir("src").unwrap() {
        let path = file.unwrap().path();
        let text = fs::read_to_string(&path).unwrap();
        for word in forbidden {
            let found = text.lines().find(|line| line.contains(word) && !line.contains("self.write("));
            assert!(found.is_none(), "{}: {word} in {found:?}", path.display());
        }
    }
}
