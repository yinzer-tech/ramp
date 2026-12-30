//! Every screen must look like its picture in shots/. After changing one on
//! purpose, run `cargo run -p preview -- shots` and look at what changed.

use std::fs;
use std::path::Path;

use ui::Pixmap;

#[test]
fn screens_match_their_pictures() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let failed = root.join("build/shots-failed");
    let _ = fs::remove_dir_all(&failed);
    fs::create_dir_all(&failed).unwrap();
    let work = std::env::temp_dir().join(format!("ramp-shots-{}", std::process::id()));
    let mut wrong = Vec::new();
    for (name, picture) in preview::shots(&work).unwrap() {
        let same = Pixmap::load_png(root.join("shots").join(&name)).is_ok_and(|kept| {
            kept.width() == picture.width()
                && kept.height() == picture.height()
                // Rounding differs a little between processors.
                && kept.data().iter().zip(picture.data()).all(|(a, b)| a.abs_diff(*b) <= 3)
        });
        if !same {
            picture.save_png(failed.join(&name)).unwrap();
            wrong.push(name);
        }
    }
    let _ = fs::remove_dir_all(work);
    assert!(wrong.is_empty(), "different from shots/, see build/shots-failed: {wrong:#?}");
}
