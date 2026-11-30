//! Muelle Pro's mascots: smooth vector drawings instead of pixel art.
//!
//! Each character and face is an SVG in `assets/mascots` (the Settings
//! previews use the same files). They are drawn here, at the size the pixel
//! art had, so the acts, their timing and their placement stay as they are;
//! mid-step, the body lifts a little, as a hop.

use muelle_shell::icons::IconImage;
use resvg::{tiny_skia, usvg};

use super::{Character, Face};

fn source(character: Character, face: Face) -> &'static str {
    match (character, face) {
        (Character::Crab, Face::Neutral) => {
            include_str!("../../../../assets/mascots/crab-neutral.svg")
        }
        (Character::Crab, Face::Happy) => include_str!("../../../../assets/mascots/crab-happy.svg"),
        (Character::Crab, Face::Love) => include_str!("../../../../assets/mascots/crab-love.svg"),
        (Character::Crab, Face::Sad) => include_str!("../../../../assets/mascots/crab-sad.svg"),
        (Character::Crab, Face::Sleep) => include_str!("../../../../assets/mascots/crab-sleep.svg"),
        (Character::Cat, Face::Neutral) => {
            include_str!("../../../../assets/mascots/cat-neutral.svg")
        }
        (Character::Cat, Face::Happy) => include_str!("../../../../assets/mascots/cat-happy.svg"),
        (Character::Cat, Face::Love) => include_str!("../../../../assets/mascots/cat-love.svg"),
        (Character::Cat, Face::Sad) => include_str!("../../../../assets/mascots/cat-sad.svg"),
        (Character::Cat, Face::Sleep) => include_str!("../../../../assets/mascots/cat-sleep.svg"),
        (Character::Fox, Face::Neutral) => {
            include_str!("../../../../assets/mascots/fox-neutral.svg")
        }
        (Character::Fox, Face::Happy) => include_str!("../../../../assets/mascots/fox-happy.svg"),
        (Character::Fox, Face::Love) => include_str!("../../../../assets/mascots/fox-love.svg"),
        (Character::Fox, Face::Sad) => include_str!("../../../../assets/mascots/fox-sad.svg"),
        (Character::Fox, Face::Sleep) => include_str!("../../../../assets/mascots/fox-sleep.svg"),
        (Character::Capybara, Face::Neutral) => {
            include_str!("../../../../assets/mascots/capybara-neutral.svg")
        }
        (Character::Capybara, Face::Happy) => {
            include_str!("../../../../assets/mascots/capybara-happy.svg")
        }
        (Character::Capybara, Face::Love) => {
            include_str!("../../../../assets/mascots/capybara-love.svg")
        }
        (Character::Capybara, Face::Sad) => {
            include_str!("../../../../assets/mascots/capybara-sad.svg")
        }
        (Character::Capybara, Face::Sleep) => {
            include_str!("../../../../assets/mascots/capybara-sleep.svg")
        }
        (Character::Mochi, Face::Neutral) => {
            include_str!("../../../../assets/mascots/mochi-neutral.svg")
        }
        (Character::Mochi, Face::Happy) => {
            include_str!("../../../../assets/mascots/mochi-happy.svg")
        }
        (Character::Mochi, Face::Love) => include_str!("../../../../assets/mascots/mochi-love.svg"),
        (Character::Mochi, Face::Sad) => include_str!("../../../../assets/mascots/mochi-sad.svg"),
        (Character::Mochi, Face::Sleep) => {
            include_str!("../../../../assets/mascots/mochi-sleep.svg")
        }
        (Character::Girl, Face::Neutral) => {
            include_str!("../../../../assets/mascots/girl-neutral.svg")
        }
        (Character::Girl, Face::Happy) => include_str!("../../../../assets/mascots/girl-happy.svg"),
        (Character::Girl, Face::Love) => include_str!("../../../../assets/mascots/girl-love.svg"),
        (Character::Girl, Face::Sad) => include_str!("../../../../assets/mascots/girl-sad.svg"),
        (Character::Girl, Face::Sleep) => include_str!("../../../../assets/mascots/girl-sleep.svg"),
    }
}

/// `character` with `face` filling `width` x `height`, standing on its
/// bottom edge; `None` if the drawing cannot be made.
pub fn render(
    character: Character,
    face: Face,
    step: bool,
    width: u32,
    height: u32,
) -> Option<IconImage> {
    let tree = usvg::Tree::from_str(source(character, face), &usvg::Options::default()).ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
    let size = tree.size();
    let scale = (width as f32 / size.width()).min(height as f32 / size.height());
    let left = (width as f32 - size.width() * scale) / 2.0;
    let hop = if step { 3.0 * scale } else { 0.0 };
    let top = height as f32 - size.height() * scale - hop;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, left, top),
        &mut pixmap.as_mut(),
    );
    // Premultiplied RGBA to the premultiplied BGRA the compositor takes.
    let mut bgra = pixmap.take();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(IconImage {
        width,
        height,
        bgra,
    })
}
