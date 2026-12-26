//! Replies to requests and calls, in the browser and without one.
use super::{only_the_wrong_lines_fail, MANIFEST};

#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn seeded_web_replies_and_requests_match_the_hostless_driver() {
    let app = r#"type Meal = { id: string, title: string }
source meals(term: string) -> Meal[]:
  url "https://api.example.com/meals?q={term}"
  header "X-Client" "exact"
source save(id: string, title: string) -> Meal:
  method "PUT"
  url "https://api.example.com/meals/{id}"
  body json
component App:
  state term = "a"
  resource shown = meals(term) as shape Meal[]
  mutation saved as shape Meal
  action next:
    term = "b"
  action keep:
    send saved = save("1", "Kürbis")
  view:
    column:
      match shown:
        Pending:
          text "loading" testId="meals"
        Failed(e):
          text "failed" testId="meals"
        Ok(all):
          text `${all.length}` testId="meals"
      text (failed(saved) ? "not saved" : pending(saved) ? "saving" : match saved { case some(m) => m.title, case none => "" }) testId="saved"
      button "Next" testId="next" press=next
      button "Keep" testId="keep" press=keep
"#;
    let feed = r#"type News = { title: string }
source news() -> News?:
  url "https://api.example.com/news"
component App:
  state live = false
  resource latest = news() when live as shape News?
  action listen:
    live = !live
  action heard:
    live = true
  view:
    column:
      text (pending(latest) ? "listening" : "off") testId="news"
      button "Listen" testId="listen" press=listen
"#;
    let suite = r#"answer fetch "https://api.example.com/meals" method GET with 200 header "ETag" "1" [{"id":"1","title":"Kürbis"}]
test "answer":
  expect text "meals" == "1"
  expect request GET "https://api.example.com/meals?q=a"
  expect no requests
  expect fetch "https://api.example.com/" has header "x-client"
  tap "next"
  expect fetch "https://api.example.com/meals" method GET times == 2
  expect fetch "https://api.example.com/meals" times == 1 // wrong
test "send":
  answer fetch "https://api.example.com/meals/" method PUT with 201 {"id":"1","title":"Kürbis"}
  tap "keep"
  expect text "saved" == "Kürbis"
  expect request PUT "https://api.example.com/meals/1" {"id":"1","title":"Kürbis"}
  tap "keep"
  expect request PUT "https://api.example.com/meals/1" {"id":"1","title":"Suppe"} // wrong
test "status":
  answer fetch "https://api.example.com/meals/" with 500 "broken"
  tap "keep"
  expect text "saved" == "not saved"
  expect fetch "https://api.example.com/meals/" has header "Authorization" // wrong
test "lost connection":
  fail fetch "https://api.example.com/meals?q=a" times 1
  expect text "meals" == "failed"
  tap "next"
  expect text "meals" == "1"
  expect no requests // wrong
test "timeout":
  fail fetch "https://api.example.com/meals?q=a" as timeout times 1
  expect text "meals" == "1" // wrong
test "refused":
  fail fetch "https://api.example.com/meals?q=a" as refused times 1
  expect text "meals" == "1" // wrong
test "unread reply":
  fail fetch "https://api.example.com/meals?q=a" as decode times 1
  expect text "meals" == "1" // wrong
test "unused failure":
  fail fetch "https://api.example.com/meals/" times 1 // wrong
  expect text "meals" == "1"
test "no reply":
  tap "keep" // wrong
  expect text "saved" == "saving"
test "cleared":
  pass fetch "https://api.example.com/meals"
  tap "next"
  expect text "meals" == "loading"
  expect request GET "https://api.example.com/meals?q=b"
  expect text "meals" == "1" // wrong
test "first replies":
  before data
  expect text "meals" == "loading"
  tap "next"
  expect text "meals" == "loading" // wrong
test "cancelled read":
  before data
  defer fetch "https://api.example.com/" method GET
  tap "next"
  release fetch "https://api.example.com/" method GET times 2 // wrong
"#;
    let listening = r#"test "stream":
  tap "listen"
  expect request GET "https://api.example.com/news"
  expect text "news" == "listening"
  tap "listen"
  expect text "news" == "off"
  tap "listen"
  expect fetch "https://api.example.com/news" times == 1 // wrong
"#;
    let functions = r#"export const shout = (term: string): string => term.toUpperCase();
export async function save(term: string): Promise<{ id: string }> {
  return { id: `saved ${term}` };
}
"#;
    let caller = r#"type Saved = { id: string }
component App:
  state term = "a"
  resource loud = shout(term) as shape string
  mutation saved as shape Saved
  action next:
    term = `${term}b`
  action keep:
    send saved = save(term)
  view:
    column:
      text (pending(loud) ? "waiting" : failed(loud) ? "failed" : loud) testId="loud"
      text (pending(saved) ? "saving" : match saved { case some(s) => s.id, case none => "" }) testId="saved"
      text (match failure(saved) { case some(f) => f.code, case none => "" }) testId="failure"
      button "Next" testId="next" press=next
      button "Keep" testId="keep" press=keep
"#;
    let calls = r#"test "own functions":
  tap "keep"
  expect text "loud" == "A"
  expect text "saved" == "saved a"
  expect no requests
  expect text "saved" == "saved b" // wrong
test "answers":
  answer call "shout" with "BAR"
  answer call "save" with {"id":"7"}
  tap "next"
  tap "keep"
  expect text "saved" == "7"
  answer call "shout" with "NEW"
  expect text "loud" == "BAR"
  tap "next"
  expect text "loud" == "BAR" // wrong
test "failures":
  fail call "shout" as bad-arguments times 1
  fail call "save" as error "card_declined" times 1
  expect text "loud" == "failed"
  tap "next"
  expect text "loud" == "AB"
  tap "keep"
  expect text "failure" == "card_declined"
  tap "keep"
  expect text "failure" == "card_declined" // wrong
test "unused failure":
  fail call "save" as unavailable times 1 // wrong
  tap "next"
test "another shape":
  answer call "save" with {"name":"7"} // wrong
  tap "keep"
test "first calls":
  before data
  expect text "loud" == "waiting"
  tap "keep"
  expect text "loud" == "A"
  expect text "saved" == "saved a"
  expect text "loud" == "waiting" // wrong
test "held send":
  defer send saved
  tap "keep"
  expect text "saved" == "saving"
  release send saved
  expect text "saved" == "saved a"
  release send saved // wrong
test "held answer":
  answer call "save" with {"id":"7"}
  defer send saved
  tap "keep"
  expect text "saved" == "saving"
  release send saved
  expect text "saved" == "saving" // wrong
test "another mutation":
  defer send other // wrong
"#;
    let reader = r#"use openBrowser, BrowserResult from "@exact/in-app-browser"
component App:
  mutation reader as shape BrowserResult
  action read:
    send reader = openBrowser(url="https://example.org/")
  view:
    column:
      button "Source" press=read testId="source"
      text (failed(reader) ? "failed" : pending(reader) ? "open" : match reader { case some(r) => "closed", case none => "" }) testId="status"
"#;
    let reading = r#"test "module answer":
  answer call "openBrowser" with {"dismissed":true}
  defer send reader
  tap "source"
  expect text "status" == "open"
  release send reader
  expect text "status" == "closed"
  expect text "status" == "open" // wrong
test "module failure":
  fail call "openBrowser" as unavailable times 1
  tap "source"
  expect text "status" == "failed"
  expect text "status" == "closed" // wrong
"#;
    let links = r#"use openBrowser, BrowserResult from "@exact/in-app-browser"
routes nav:
  home "/"
    more "/more"
component App:
  action go:
    nav = push(nav, path("more"))
  action leave:
    nav = back(nav)
  view:
    main:
      button "More" press=go testId="go"
      button "Back" press=leave testId="leave"
      for e in stack(nav) key=e.id:
        for page in ["privacy", "terms"] key=page:
          ExternalLink(page=page, id=`${e.name}-${page}`)
component ExternalLink(page: string, id: string):
  mutation opened as shape BrowserResult
  action open:
    send opened = openBrowser(url=`https://example.org/${page}`)
  view:
    button page press=open testId=id
    text (pending(opened) ? "open" : match opened { case some(r) => "closed", case none => "ready" }) testId=`${id}-status`
"#;
    let opening = r#"answer call "openBrowser" with {"dismissed":true}
test "a link keeps its own answer":
  defer call "openBrowser"
  tap "home-terms"
  tap "go"
  expect text "home-terms-status" == "open"
  expect text "home-privacy-status" == "ready"
  expect text "more-terms-status" == "ready"
  release call "openBrowser"
  expect text "home-terms-status" == "closed"
  expect text "more-terms-status" == "ready"
  expect text "home-privacy-status" == "closed" // wrong
test "a link that left gets no answer":
  tap "go"
  defer call "openBrowser"
  tap "more-terms"
  tap "leave"
  tap "go"
  release call "openBrowser"
  expect text "more-terms-status" == "ready"
  expect text "more-terms-status" == "closed" // wrong
"#;
    let packages = r#""packages":["@exact/in-app-browser"]"#;
    let near = r#"import { getCurrentPosition } from "@exact/location";
export async function near(label: string): Promise<{ text: string }> {
  const place = await getCurrentPosition();
  return { text: place.coords !== undefined ? `${label} ${place.coords.latitude}` : place.status };
}
"#;
    let finder = r#"type Found = { text: string }
component App:
  mutation place as shape Found
  action find:
    send place = near("Near")
  view:
    column:
      button "Find me" press=find testId="find"
      text (failed(place) ? "failed" : pending(place) ? "looking" : match place { case some(p) => p.text, case none => "" }) testId="place"
"#;
    let finding = r#"answer call "getCurrentPosition" with {"status":"located","coords":{"latitude":37.5,"longitude":-122.25,"accuracy":80}}
test "imported operation":
  tap "find"
  expect text "place" == "Near 37.5"
  fail call "getCurrentPosition" as unavailable times 1
  tap "find"
  expect text "place" == "failed"
  expect text "place" == "Near 37.5" // wrong
test "the function runs while its reply waits":
  defer send place
  tap "find"
  fail call "getCurrentPosition" as unavailable times 1 // wrong
  expect text "place" == "looking"
  release send place
  expect text "place" == "Near 37.5"
"#;
    let located = r#""packages":["@exact/location"],"grants":["geolocation"],
"apple":{"permissions":{"NSLocationWhenInUseUsageDescription":"Shows what is near you."}},
"permissions":{"android.permission.ACCESS_COARSE_LOCATION":"Shows what is near you."}"#;
    let streams = r#""event_streams":{"latest":{"on_open":"heard","on_event":"heard","on_end":"heard","idle_ms":60000}}"#;
    let app_json =
        |rest: &str| format!(r#"{{"app":{{"id":"example.test","name":"Test"}},{rest}}}"#);
    let grants = r#""grants":["net.fetch https://api.example.com"]"#;
    for (manifest, app, functions, suite) in [
        (grants, app, "", suite),
        (&format!("{grants},{streams}"), feed, "", listening),
        (grants, caller, functions, calls),
        (packages, reader, "", reading),
        (packages, links, "", opening),
        (located, finder, near, finding),
    ] {
        only_the_wrong_lines_fail(&app_json(manifest), app, functions, suite);
    }
}

#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn seeded_web_calls_obey_the_clock_the_checks_and_reload() {
    let app = r#"use openBrowser, BrowserResult from "@exact/in-app-browser"
type Note = { title: string }
source note(id: string) -> Note:
  url "https://api.example.com/notes/{id}"
component App:
  state count = 0
  state term = "a"
  state id = "1"
  mutation reader as shape BrowserResult
  mutation saved as shape Note
  mutation listed as shape Note parallel
  resource shown = note(id) as shape Note
  resource loud = shout(term) as shape string
  action read:
    send reader = openBrowser(url="https://example.org/")
  action keep:
    send saved = keepNote(term)
  action keepEach(id: string):
    send listed = keepNote(id) key=id
  action more:
    term = `${term}b`
  action another:
    id = "2"
  action tick:
    let next = count + 1
    count = next
    send saved = keepNote(`t${next}`)
  task beat when count < 3:
    every(100, tick)
  view:
    column:
      button "Source" press=read testId="source"
      button "Keep" press=keep testId="keep"
      button "More" press=more testId="more"
      button "Next" press=another testId="next"
      text (failed(reader) ? "failed" : pending(reader) ? "open" : match reader { case some(r) => "closed", case none => "" }) testId="status"
      text (pending(shown) ? "waiting" : failed(shown) ? "failed" : shown.title) testId="note"
      text (pending(loud) ? "waiting" : failed(loud) ? "failed" : loud) testId="loud"
      text (pending(saved) ? "saving" : match saved { case some(s) => s.title, case none => "" }) testId="saved"
      text `${count}` testId="count"
      for item in ["p", "q"] key=item:
        button `Keep ${item}` press=keepEach(item) testId=`keep-${item}`
        text (pending(listed, item) ? "saving" : "idle") testId=`state-${item}`
"#;
    let functions = r#"export const shout = (term: string): string => term.toUpperCase();
export async function keepNote(term: string): Promise<{ title: string }> {
  return { title: `saved ${term}` };
}
"#;
    let suite = r#"answer fetch "https://api.example.com/notes/" with 200 {"title":"One"}
test "sends of a package":
  answer call "openBrowser" with {"dismissed":true}
  expect sent openBrowser times == 0
  tap "source"
  expect sent openBrowser times == 1
  expect sent openBrowser.0.url == "https://example.org/"
  expect state reader.dismissed == true
  expect no failures
  expect sent openBrowser times == 2 // wrong
test "a refused package call":
  fail call "openBrowser" as unavailable times 1
  tap "source"
  expect no failures
  expect refusal "reader"
  expect refusal "reader" // wrong
test "a refused read":
  fail call "shout" as unavailable times 1
  expect text "loud" == "failed"
  tap "more"
  expect text "loud" == "AB"
  expect no failures
  fail fetch "https://api.example.com/notes/2" times 1
  tap "next"
  expect text "note" == "failed"
  expect no failures
  expect text "note" == "One" // wrong
test "held until time":
  before data
  clock +50
  expect text "note" == "One"
  expect state count == 0
  clock +60
  expect state count == 1
  expect sent keepNote times == 1
  expect text "saved" == "saved t1"
  expect sent keepNote times == 0 // wrong
test "a timer sends and the reply waits":
  defer send saved
  clock +100
  expect text "saved" == "saving"
  clock +100
  expect state count == 2
  release send saved
  expect text "saved" == "saved t2"
  expect sent keepNote times == 3 // wrong
test "keyed sends":
  defer send listed
  tap "keep-p"
  expect text "state-p" == "saving"
  expect text "state-q" == "idle"
  release send listed
  expect text "state-p" == "idle"
  expect sent keepNote.0 == "q" // wrong
test "a cancelled read is not held":
  before data
  defer call "shout"
  tap "more"
  release call "shout" times 2 // wrong
test "reload before data":
  before data
  expect text "loud" == "waiting"
  reload
  expect text "note" == "One"
  expect text "loud" == "A"
  expect fetch "https://api.example.com/" times == 2
  expect text "loud" == "waiting" // wrong
test "a failure after a reload":
  reload
  fail call "shout" as unavailable times 1
  tap "more"
  expect text "loud" == "failed"
  expect no failures
  fail call "keepNote" as error "card" times 1
  tap "keep"
  expect refusal "saved"
  expect no failures
  expect refusal "saved" // wrong
test "held failure":
  defer send saved
  fail call "keepNote" as error "card" times 1
  tap "keep"
  expect no failures
  release send saved
  expect no failures
  expect refusal "saved"
  expect state count == 1 // wrong
"#;
    let manifest = MANIFEST.replacen('{', r#"{"packages":["@exact/in-app-browser"],"#, 1);
    only_the_wrong_lines_fail(&manifest, app, functions, suite);
}

#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn seeded_web_pages_of_a_read_match_the_hostless_driver() {
    let app = r#"type Page = { items: string[], token: string? }
component App:
  resource feed = batch(cursor)
    pages cursor: string
    next page => page.token
    limit 3
    as shape Page
  derive rows = feed.map(p => p.items).flat()
  action again:
    retry feed
  action further:
    more feed
  view:
    column:
      text (pending(feed) ? "waiting" : failed(feed) ? "failed" : rows.join(" ")) testId="rows"
      text (failedMore(feed) ? "no more" : pendingMore(feed) ? "asking" : "") testId="more"
      button "Again" press=again testId="again"
      button "Further" press=further testId="further"
"#;
    let functions = r#"export async function batch(cursor: string | null): Promise<{ items: string[], token: string | null }> {
  return cursor === null ? { items: ["a", "b"], token: "2" } : { items: ["c"], token: null };
}
"#;
    let suite = r#"test "own pages":
  expect text "rows" == "a b"
  tap "further"
  expect text "rows" == "a b c"
  expect no failures
  expect text "rows" == "x" // wrong
test "a first page that fails":
  fail call "batch" as unavailable times 1
  expect text "rows" == "failed"
  expect no failures
  tap "again"
  expect text "rows" == "a b"
  expect no failures
  expect text "rows" == "x" // wrong
test "a next page that fails":
  fail call "batch" as unavailable times 2
  tap "again"
  tap "again"
  expect text "rows" == "a b"
  fail call "batch" as unavailable times 1
  tap "further"
  expect text "more" == "no more"
  expect no failures
  tap "again"
  expect text "rows" == "a b c"
  expect no failures
  expect text "rows" == "x" // wrong
test "a held page":
  before data
  defer call "batch"
  expect text "rows" == "waiting"
  clock data
  expect text "rows" == "waiting"
  release call "batch" times 1
  expect text "rows" == "a b"
  tap "further"
  expect text "more" == "asking"
  release call "batch"
  expect text "rows" == "a b c"
  expect text "rows" == "x" // wrong
test "an answered page":
  answer call "batch" with {"items":["z"],"token":null}
  expect text "rows" == "z"
  expect text "rows" == "x" // wrong
"#;
    only_the_wrong_lines_fail(MANIFEST, app, functions, suite);
}

#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn seeded_web_deferred_replies_match_the_hostless_driver() {
    macro_rules! fixture {
        ($path:literal) => {
            include_str!(concat!("../../../../session/tests/fixtures/", $path))
        };
    }
    let manifest = MANIFEST.replace("api.example.com", "notes.example");
    only_the_wrong_lines_fail(
        &manifest,
        fixture!("late-replies/app.contract"),
        "",
        fixture!("late-replies/app.test.contract"),
    );
    only_the_wrong_lines_fail(
        &manifest,
        fixture!("held-calls/app.contract"),
        fixture!("held-calls/app.ts"),
        fixture!("held-calls/app.test.contract"),
    );
}

#[test]
#[ignore = "compares a browser publication with the hostless driver"]
fn seeded_web_resize_matches_the_hostless_driver() {
    let app = r#"type Window = { width: number, height: number }
type Note = { title: string }
source note(id: string) -> Note:
  url "https://api.example.com/{id}"
style side:
  width=100  height=50
  @media (min-width: 600px):
    width=200
component App:
  state count = 0
  resource view = exactViewport() as shape Window
  resource first = note("first") as shape Note
  resource more = note("more") when view.width >= 600 as shape Note
  derive wide = view.width >= 600
  action press:
    count = count + 1
  view:
    column width="100%" height="100%" testId="page":
      text `${view.width}x${view.height}` testId="size"
      text (pending(first) ? "waiting" : first.title) testId="first"
      text (wide ? pending(more) ? "asking" : more.title : "narrow") testId="more"
      if wide:
        text "Wide" testId="wide"
      box class=side testId="side"
      button "Press" press=press testId="press"
"#;
    let suite = r#"answer fetch "https://api.example.com/" with 200 {"title":"One"}
test "a wider window":
  size 400x600
  expect text "size" == "400x600"
  expect tree missing "wide"
  expect layout "side" width == 100
  expect fetch "https://api.example.com/more" times == 0
  resize 700x500
  expect text "size" == "700x500"
  expect tree has "wide"
  expect layout "page" width == 700
  expect layout "page" height == 500
  expect layout "side" width == 200
  expect state wide == true
  expect text "more" == "One"
  expect fetch "https://api.example.com/more" times == 1
  resize 400x600
  expect tree missing "wide"
  expect layout "side" width == 100
  expect text "more" == "narrow"
  expect state wide == true // wrong
test "a reload keeps the size":
  size 400x600
  resize 640x480
  reload
  expect layout "page" width == 640
  expect layout "page" height == 480
  expect text "size" == "640x480"
  expect text "size" == "400x600" // wrong
test "held replies stay held":
  size 400x600
  before data
  resize 800x600
  expect text "first" == "waiting"
  expect text "more" == "asking"
  clock data
  expect text "first" == "One"
  expect text "more" == "asking" // wrong
test "the requests since the last input":
  size 400x600
  resize 500x600
  expect request GET "https://api.example.com/first"
  resize 800x600
  expect request GET "https://api.example.com/more"
  expect no requests
  expect text "size" == "400x600" // wrong
test "a tap in the new window":
  resize 700x300
  resize 700x300
  tap "press"
  expect state count == 1
  expect no requests
  expect layout "page" height == 600 // wrong
"#;
    only_the_wrong_lines_fail(MANIFEST, app, "", suite);
}
