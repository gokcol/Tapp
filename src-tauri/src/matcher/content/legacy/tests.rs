use super::*;
use std::io::Write;

static ACTIVE: AtomicBool = AtomicBool::new(false);

fn package(streams: &[(&str, &[u8])]) -> Vec<u8> {
    let mut file = cfb::CompoundFile::create(Cursor::new(Vec::new())).unwrap();
    for &(name, bytes) in streams {
        file.create_stream(name).unwrap().write_all(bytes).unwrap();
    }
    file.into_inner().into_inner()
}

fn wide(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn set(buf: &mut [u8], pos: usize, value: u32) {
    buf[pos..pos + 4].copy_from_slice(&value.to_le_bytes());
}

#[test]
fn word_uses_active_pieces_and_stops_before_comments() {
    let mut data = vec![0; 1024];
    data.extend(wide("İzmir\rprivate comment"));
    data.extend(b"Caf\xe9\r");
    set(&mut data, 0, 0x00c1a5ec);
    set(&mut data, 0x4c, 11);
    let mut table = vec![1, 2, 0, 0, 0, 2];
    table.extend(28u32.to_le_bytes());
    table.extend([0u32, 5, 26].into_iter().flat_map(u32::to_le_bytes));
    table.extend([0; 16]);
    set(&mut table, 24, 0x4000_0000 | ((data.len() as u32 - 5) * 2));
    set(&mut table, 32, 1024);
    set(&mut data, 0x1a6, table.len() as u32);
    let package_doc =
        |data: &[u8], table: &[u8]| package(&[("WordDocument", data), ("0Table", table)]);
    let doc = extract(&package_doc(&data, &table), "doc", &ACTIVE).unwrap();
    assert!(doc.locations.paragraphs);
    assert_eq!(doc.text, "Café\nİzmir\n");
    set(&mut table, 32, 0x3fff_ffff);
    assert!(extract(&package_doc(&data, &table), "doc", &ACTIVE).is_err());
    data[11] |= 1;
    assert_eq!(
        extract(&package_doc(&data, &table), "doc", &ACTIVE).err(),
        Some("encrypted")
    );
}

fn record(kind: u16, body: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0, 0];
    bytes.extend(kind.to_le_bytes());
    bytes.extend((body.len() as u32).to_le_bytes());
    bytes.extend(body);
    bytes
}

#[test]
fn slide_list_controls_order_and_skips_unreferenced_slide_text() {
    let mut list = record(1011, &3u32.to_le_bytes());
    list.extend(record(4008, b"Caf\xe9"));
    list.extend(record(1011, &2u32.to_le_bytes()));
    let mut data = record(1000, &record(4080, &list));
    let second = data.len() as u32;
    data.extend(record(
        1006,
        &record(1036, &record(0xf00d, &record(4000, &wide("İstanbul")))),
    ));
    let first = data.len() as u32;
    data.extend(record(1006, &[]));
    data.extend(record(1006, &record(4008, b"removed slide")));
    let dir = data.len() as u32;
    let refs: Vec<_> = [0x00300001, 0, second, first]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    data.extend(record(6002, &refs));
    let edit = data.len() as u32;
    let mut metadata = [0; 28];
    set(&mut metadata, 12, dir);
    set(&mut metadata, 16, 1);
    data.extend(record(4085, &metadata));
    let mut user = [0; 20];
    set(&mut user, 4, 0xe391c05f);
    set(&mut user, 8, edit);
    let ppt = |user: &[u8]| {
        package(&[
            ("Current User", &record(4086, user)),
            ("PowerPoint Document", &data),
        ])
    };
    for ext in ["ppt", "pps"] {
        let doc = extract(&ppt(&user), ext, &ACTIVE).unwrap();
        assert_eq!(doc.text, "Café\nİstanbul\n");
        assert!(doc.locations.slides);
        assert_eq!(doc.locations.page_starts, [0, "Café\n".len()]);
    }
    set(&mut user, 8, 0xffff_ffff);
    assert!(extract(&ppt(&user), "ppt", &ACTIVE).is_err());
}

#[test]
fn outlook_subject_sender_body_and_html_fallback() {
    let mail = package(&[
        ("__substg1.0_0037001F", &wide("Müşteri")),
        ("__substg1.0_0C1A001E", b"Andr\xe9"),
        ("__substg1.0_1000001F", &wide("Teslimat\r\nYarın\0")),
        ("__substg1.0_10130102", b"<p>duplicate</p>"),
        ("__substg1.0_37010102", b"attachment"),
    ]);
    let doc = extract(&mail, "msg", &ACTIVE).unwrap();
    assert_eq!(doc.text, "Müşteri\nAndré\nTeslimat\nYarın\n");
    let mut props = [0; 48];
    set(&mut props, 32, 0x3fde0003);
    set(&mut props, 40, 1254);
    let html = package(&[
        ("__properties_version1.0", &props),
        (
            "__substg1.0_10130102",
            b"<p>\xddzmir</p><script>hidden</script>",
        ),
    ]);
    assert_eq!(extract(&html, "msg", &ACTIVE).unwrap().text.trim(), "İzmir");
    let partial = package(&[
        ("__substg1.0_0037001F", &wide("Trip")),
        ("__substg1.0_10090102", b"compressed only"),
    ]);
    let doc = extract(&partial, "msg", &ACTIVE).unwrap();
    assert_eq!(doc.text.trim(), "Trip");
    assert!(doc.locations.incomplete);
}

#[test]
fn malformed_and_cancelled_legacy_files_fail_closed() {
    for ext in ["doc", "ppt", "pps", "msg"] {
        assert!(extract(b"not a compound file", ext, &ACTIVE).is_err());
        assert_eq!(
            extract(&[], ext, &AtomicBool::new(true)).err(),
            Some("cancelled")
        );
    }
    let broken = package(&[("__substg1.0_1000001F", &[0xff])]);
    assert_eq!(extract(&broken, "msg", &ACTIVE).err(), Some(BAD));
    let mut header = vec![0; 0x1aa];
    set(&mut header, 0, 0x00c1a5ec);
    set(&mut header, 0x4c, u32::MAX);
    let oversized = package(&[("WordDocument", &header)]);
    assert_eq!(extract(&oversized, "doc", &ACTIVE).err(), Some(LIMIT));
}
