//! Not run by default: opens the real editors. `EDITOR=photo|vector DIR=project FILE=art/x cargo test --test live -- --ignored --nocapture`

use platen::link::{Event, Live, PHOTO, VECTOR};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

#[test]
#[ignore = "opens PhotoCraft or VectorCraft on screen"]
fn follow_a_real_editor() {
    let var = |v: &str| std::env::var(v).unwrap_or_else(|_| panic!("set {v}"));
    let editor = if var("EDITOR") == "photo" { &PHOTO } else { &VECTOR };
    let (tx, rx) = mpsc::channel();
    let live = Live::start(editor, &PathBuf::from(var("DIR")), &PathBuf::from(var("FILE")), move |e| {
        let _ = tx.send(e);
    })
    .unwrap();
    let start = std::time::Instant::now();
    while let Ok(e) = rx.recv_timeout(Duration::from_secs(25)) {
        let what = match e {
            Event::Linked => "linked".into(),
            Event::OnSave => "on save only".into(),
            Event::Draft { file, image } => format!(
                "draft of {file}, {:?}, middle {:?}",
                image.dimensions(),
                image.get_pixel(image.width() / 2, image.height() / 2)
            ),
            Event::Settled { file } => format!("settled {file}"),
            Event::Failed(e) => format!("failed: {e}"),
            Event::Closed => "closed".into(),
        };
        println!("{:>6} ms  {what}", start.elapsed().as_millis());
        if what == "closed" {
            break;
        }
    }
    drop(live);
}
