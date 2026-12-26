use super::*;
use crate::tests::Measured;

fn read(session: &mut Session, names: &str) -> Result<String, i32> {
    let (mut text, mut size) = (std::ptr::null(), 0);
    let raw = std::ptr::from_mut(session).cast();
    let answer = unsafe {
        exact_session_widget_values(
            raw,
            names.as_ptr(),
            names.len(),
            &raw mut text,
            &raw mut size,
        )
    };
    if answer < 1 {
        return Err(answer);
    }
    let text = unsafe { std::slice::from_raw_parts(text, size) };
    Ok(String::from_utf8(text.to_vec()).unwrap())
}

#[test]
fn a_value_waits_for_its_resources_and_is_a_line_for_each_date() {
    let empty = "Entry(date=1, props=Props(title=\"\", at=none))";
    let long = [empty; 101].join(", ");
    let source = r#"type Props = { title: string, at: number? }
type Entry = { date: number, props: Props }
component App:
  state title = "Tea \"1\"\nand 2"
  state cleared: Entry[] = []
  resource feed = exactFetch("https://example.com/entries.json") as shape Entry[]
  resource clock = exactTime()
  derive next = [Entry(date=2, props=Props(title=title, at=none)), Entry(date=1, props=Props(title="", at=some(3)))]
  derive long = [LONG]
  derive wide = [Entry(date=1, props=Props(title="WIDE", at=none))]
  view:
    text "{feed.length} {clock.firstDayOfWeek} {next.length} {long.length} {wide.length} {cleared.length}"
"#;
    let source = source
        .replace("LONG", &long)
        .replace("WIDE", &"w".repeat(BYTES));
    let plan = contract::compile(&source).unwrap().encode();
    let mut session =
        Session::boot::<false>(&plan, 906, 390., 700., 17., Box::new(Measured)).unwrap();
    assert!(session.open("/"), "{}", session.error);
    let shape = r#"["{title:s,at:?n,}","#;
    let expected = format!("1 {shape}[\"\",3]]\n2 {shape}[\"Tea \\\"1\\\"\\nand 2\",null]]\n");
    assert_eq!(read(&mut session, "next\0clock"), Ok(expected));
    assert_eq!(read(&mut session, "next\0feed"), Err(0));
    assert_eq!(read(&mut session, "feed\0feed"), Err(0));
    assert_eq!(read(&mut session, "long"), Err(-1));
    assert_eq!(read(&mut session, "wide"), Err(-1));
    assert_eq!(read(&mut session, "cleared"), Ok(String::new()));
}
