//! Composited socket/link art for the PoE 1 vendor regex page.
//!
//! The vendor page shows the same socket chain as the reference site. Instead of relying on the
//! terminal's text glyphs, the user-provided art in `assets/` is composited into one image per
//! chain: sockets first, then the link on top, overlapping each socket by about 25% of its width.
//! One image per row also means the terminal never has to alpha-blend overlapping protocols.
//!
//! Graphics are optional. [`preload`] registers the chains with [`IconRuntime`] when the terminal
//! supports images; otherwise the caller keeps drawing the coloured glyph chain
//! ([`chain_glyphs`]) exactly as before.

use std::sync::OnceLock;

use image::RgbaImage;

use crate::icons::{IconRuntime, IconSize};
use crate::poe1_vendor::Poe1VendorToggle;

const RED_SOCKET_PNG: &[u8] = include_bytes!("../assets/red_sock33x35.png");
const GREEN_SOCKET_PNG: &[u8] = include_bytes!("../assets/green_sock33x35.png");
const BLUE_SOCKET_PNG: &[u8] = include_bytes!("../assets/blue_sock33x35.png");
const WHITE_SOCKET_PNG: &[u8] = include_bytes!("../assets/white_sock33x35.png");
const LINK_PNG: &[u8] = include_bytes!("../assets/link24x18.png");

/// How much of each neighbouring socket the link image may cover, in percent of the socket width.
/// The user's art is drawn so its left and right ends sit on the socket rims.
const LINK_OVERLAP_PERCENT: u32 = 25;

/// How many terminal columns one socket occupies. The art is roughly square and a terminal cell is
/// about twice as tall as it is wide, so two columns keep the sockets round.
const SOCKET_COLUMNS: u16 = 2;

/// One socket in a chain. `Any` is the white "any colour" socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SocketColour {
    Red,
    Green,
    Blue,
    Any,
}

impl SocketColour {
    /// The `r`/`g`/`b`/`*` letter used by the vendor labels and chain keys.
    pub fn key(self) -> char {
        match self {
            Self::Red => 'r',
            Self::Green => 'g',
            Self::Blue => 'b',
            Self::Any => '*',
        }
    }

    /// The coloured glyph used when terminal images are unavailable.
    pub fn glyph(self) -> char {
        match self {
            Self::Any => '○',
            Self::Red | Self::Green | Self::Blue => '●',
        }
    }
}

/// A chain of sockets, all joined by links or all separate.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SocketChain {
    sockets: Vec<SocketColour>,
    linked: bool,
}

impl SocketChain {
    pub fn sockets(&self) -> &[SocketColour] {
        &self.sockets
    }

    pub fn linked(&self) -> bool {
        self.linked
    }
}

/// The chain drawn for a vendor toggle, or `None` when the toggle is not a socket control.
pub fn chain_for(toggle: Poe1VendorToggle) -> Option<SocketChain> {
    // Specific colour patterns are written as `r-r-g`; the dash means a link between the sockets.
    let label = toggle.label();
    if label
        .chars()
        .all(|character| matches!(character, 'r' | 'g' | 'b' | '-' | '*'))
    {
        let mut sockets = Vec::new();
        let mut linked = false;
        for character in label.chars() {
            match character {
                'r' => sockets.push(SocketColour::Red),
                'g' => sockets.push(SocketColour::Green),
                'b' => sockets.push(SocketColour::Blue),
                '*' => sockets.push(SocketColour::Any),
                '-' => linked = true,
                _ => {}
            }
        }
        if sockets.len() >= 2 {
            return Some(SocketChain { sockets, linked });
        }
    }

    let (count, linked, coloured) = match toggle {
        Poe1VendorToggle::AnyTwoColorLink => (2, true, true),
        Poe1VendorToggle::AnyThreeColorLink => (3, true, true),
        Poe1VendorToggle::AnyFourColorLink => (4, true, true),
        Poe1VendorToggle::AnyFiveColorLink => (5, true, true),
        Poe1VendorToggle::AnySixColorLink => (6, true, true),
        Poe1VendorToggle::AnyTwoLink => (2, true, false),
        Poe1VendorToggle::AnyThreeLink => (3, true, false),
        Poe1VendorToggle::AnyFourLink => (4, true, false),
        Poe1VendorToggle::AnyFiveLink => (5, true, false),
        Poe1VendorToggle::AnySixLink => (6, true, false),
        Poe1VendorToggle::AnySixSocket => (6, false, false),
        _ => return None,
    };
    let sockets = (0..count)
        .map(|index| {
            if coloured {
                match index % 3 {
                    0 => SocketColour::Red,
                    1 => SocketColour::Green,
                    _ => SocketColour::Blue,
                }
            } else {
                SocketColour::Any
            }
        })
        .collect();
    Some(SocketChain { sockets, linked })
}

/// The chain as terminal text. Used whenever images are unavailable.
pub fn chain_glyphs(chain: &SocketChain) -> String {
    let mut text = String::with_capacity(chain.sockets.len() * 2);
    for (index, socket) in chain.sockets.iter().enumerate() {
        if index > 0 {
            text.push(if chain.linked { '─' } else { ' ' });
        }
        text.push(socket.glyph());
    }
    text
}

/// The terminal size reserved for a chain image. Each socket is [`SOCKET_COLUMNS`] wide and the
/// link is drawn inside the gaps, so it does not add columns.
pub fn chain_size(chain: &SocketChain) -> IconSize {
    IconSize::new(chain.sockets.len() as u16 * SOCKET_COLUMNS, 1)
}

/// A stable key for the protocol cache. It encodes only the visible chain, not the toggle.
pub fn chain_key(chain: &SocketChain) -> String {
    let mut key = String::from("poe1-socket-chain:");
    key.push(if chain.linked { 'L' } else { 'S' });
    for socket in &chain.sockets {
        key.push(socket.key());
    }
    key
}

/// Every distinct chain the vendor page can draw, used to warm the protocol cache before the
/// popup opens.
pub fn all_chains() -> Vec<SocketChain> {
    let mut chains = Vec::new();
    for toggle in Poe1VendorToggle::ALL {
        if let Some(chain) = chain_for(toggle)
            && !chains.contains(&chain)
        {
            chains.push(chain);
        }
    }
    chains
}

/// Register every chain image with the runtime. Safe to call every frame: already-cached chains
/// are skipped, and non-graphics terminals return immediately.
pub fn preload(runtime: &mut IconRuntime) {
    if !runtime.images_available() {
        return;
    }
    let Some(assets) = assets() else {
        tracing::warn!("socket art could not be decoded; vendor chains will use glyphs");
        return;
    };
    for chain in all_chains() {
        let key = chain_key(&chain);
        let size = chain_size(&chain);
        if runtime.has_protocol(&key, size) {
            continue;
        }
        let image = compose(&chain, assets);
        runtime.register_image(key, image::DynamicImage::ImageRgba8(image), size);
    }
}

struct SocketAssets {
    red: RgbaImage,
    green: RgbaImage,
    blue: RgbaImage,
    white: RgbaImage,
    link: RgbaImage,
}

impl SocketAssets {
    fn socket(&self, colour: SocketColour) -> &RgbaImage {
        match colour {
            SocketColour::Red => &self.red,
            SocketColour::Green => &self.green,
            SocketColour::Blue => &self.blue,
            SocketColour::Any => &self.white,
        }
    }
}

static ASSETS: OnceLock<Option<SocketAssets>> = OnceLock::new();

fn assets() -> Option<&'static SocketAssets> {
    ASSETS
        .get_or_init(|| {
            Some(SocketAssets {
                red: decode(RED_SOCKET_PNG)?,
                green: decode(GREEN_SOCKET_PNG)?,
                blue: decode(BLUE_SOCKET_PNG)?,
                white: decode(WHITE_SOCKET_PNG)?,
                link: decode(LINK_PNG)?,
            })
        })
        .as_ref()
}

fn decode(bytes: &[u8]) -> Option<RgbaImage> {
    image::load_from_memory(bytes)
        .ok()
        .map(|image| image.to_rgba8())
}

/// Compose sockets and links into one transparent image.
///
/// Sockets are placed first and links are drawn last, so the link is on top where it overlaps.
/// Consecutive sockets are separated by the part of the link that is not allowed to overlap, which
/// puts each link end about [`LINK_OVERLAP_PERCENT`] percent across the neighbouring socket.
fn compose(chain: &SocketChain, assets: &SocketAssets) -> RgbaImage {
    let socket = &assets.red;
    let (socket_width, socket_height) = socket.dimensions();
    let (link_width, link_height) = assets.link.dimensions();
    let overlap = socket_width.saturating_mul(LINK_OVERLAP_PERCENT) / 100;
    let gap = link_width.saturating_sub(overlap.saturating_mul(2));
    let pitch = socket_width.saturating_add(gap);
    let count = chain.sockets.len() as u32;
    let width = socket_width.saturating_add(pitch.saturating_mul(count.saturating_sub(1)));
    let height = socket_height.max(link_height);
    let mut canvas = RgbaImage::new(width, height);

    let socket_y = (height - socket_height) / 2;
    for (index, colour) in chain.sockets.iter().enumerate() {
        let x = index as u32 * pitch;
        image::imageops::overlay(
            &mut canvas,
            assets.socket(*colour),
            i64::from(x),
            i64::from(socket_y),
        );
    }

    if chain.linked {
        let link_y = (height - link_height) / 2;
        for index in 0..count.saturating_sub(1) {
            let seam = index * pitch + socket_width + gap / 2;
            let x = seam.saturating_sub(link_width / 2);
            image::imageops::overlay(&mut canvas, &assets.link, i64::from(x), i64::from(link_y));
        }
    }
    canvas
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn solid(width: u32, height: u32, colour: [u8; 4]) -> RgbaImage {
        RgbaImage::from_pixel(width, height, Rgba(colour))
    }

    #[test]
    fn the_vendored_art_has_the_expected_dimensions() {
        let assets = assets().expect("embedded socket art");
        assert_eq!(assets.red.dimensions(), (33, 35));
        assert_eq!(assets.green.dimensions(), (33, 35));
        assert_eq!(assets.blue.dimensions(), (33, 35));
        assert_eq!(assets.white.dimensions(), (33, 35));
        assert_eq!(assets.link.dimensions(), (24, 18));
    }

    #[test]
    fn specific_colour_patterns_become_socket_chains() {
        let chain = chain_for(Poe1VendorToggle::Rrg).expect("r-r-g");
        assert_eq!(
            chain.sockets(),
            &[SocketColour::Red, SocketColour::Red, SocketColour::Green]
        );
        assert!(chain.linked());
        assert_eq!(chain_glyphs(&chain), "●─●─●");

        let chain = chain_for(Poe1VendorToggle::RrAny).expect("r-r-*");
        assert_eq!(
            chain.sockets(),
            &[SocketColour::Red, SocketColour::Red, SocketColour::Any]
        );
        assert_eq!(chain_glyphs(&chain), "●─●─○");
    }

    #[test]
    fn any_link_and_socket_toggles_become_chains_and_others_do_not() {
        let six = chain_for(Poe1VendorToggle::AnySixLink).expect("6 links");
        assert_eq!(six.sockets().len(), 6);
        assert!(
            six.sockets()
                .iter()
                .all(|socket| *socket == SocketColour::Any)
        );
        assert!(six.linked());

        let sockets = chain_for(Poe1VendorToggle::AnySixSocket).expect("6 sockets");
        assert_eq!(sockets.sockets().len(), 6);
        assert!(!sockets.linked());
        assert_eq!(chain_glyphs(&sockets), "○ ○ ○ ○ ○ ○");

        let coloured = chain_for(Poe1VendorToggle::AnyThreeColorLink).expect("3C");
        assert_eq!(
            coloured.sockets(),
            &[SocketColour::Red, SocketColour::Green, SocketColour::Blue]
        );

        assert!(chain_for(Poe1VendorToggle::MovementTen).is_none());
        assert!(chain_for(Poe1VendorToggle::SpecLink).is_none());

        let chains = all_chains();
        let unique: std::collections::HashSet<_> = chains.iter().collect();
        assert_eq!(unique.len(), chains.len(), "chains must be deduplicated");
        // `AnyThreeColorLink` is the same [red, green, blue] chain as the `r-g-b` toggle.
        assert_eq!(chains.len(), 32, "one distinct chain per socket toggle");
    }

    #[test]
    fn chain_cells_reserve_two_columns_per_socket() {
        let chain = chain_for(Poe1VendorToggle::AnySixLink).expect("chain");
        assert_eq!(chain_size(&chain), IconSize::new(12, 1));
        assert_eq!(chain_key(&chain), "poe1-socket-chain:L******");
    }

    #[test]
    fn chain_keys_separate_linked_and_unlinked_chains() {
        let linked = SocketChain {
            sockets: vec![SocketColour::Any, SocketColour::Any],
            linked: true,
        };
        let separate = SocketChain {
            sockets: vec![SocketColour::Any, SocketColour::Any],
            linked: false,
        };
        assert_ne!(chain_key(&linked), chain_key(&separate));
        assert_ne!(chain_glyphs(&linked), chain_glyphs(&separate));
    }

    #[test]
    fn links_are_drawn_on_top_and_overlap_the_neighbouring_sockets() {
        let assets = SocketAssets {
            red: solid(8, 8, [255, 0, 0, 255]),
            green: solid(8, 8, [0, 255, 0, 255]),
            blue: solid(8, 8, [0, 0, 255, 255]),
            white: solid(8, 8, [255, 255, 255, 255]),
            link: solid(8, 8, [255, 255, 0, 255]),
        };
        let chain = SocketChain {
            sockets: vec![SocketColour::Red, SocketColour::Green],
            linked: true,
        };
        let image = compose(&chain, &assets);
        // overlap = 2, gap = 4, pitch = 12, width = 8 + 12 = 20.
        assert_eq!(image.dimensions(), (20, 8));
        // The link spans 6..14. Its pixels win over both socket rims (order: sockets, then link).
        assert_eq!(image.get_pixel(6, 4), &Rgba([255, 255, 0, 255]));
        assert_eq!(image.get_pixel(7, 4), &Rgba([255, 255, 0, 255]));
        assert_eq!(image.get_pixel(8, 4), &Rgba([255, 255, 0, 255]));
        assert_eq!(image.get_pixel(5, 4), &Rgba([255, 0, 0, 255]));
        assert_eq!(image.get_pixel(12, 4), &Rgba([255, 255, 0, 255]));
        assert_eq!(image.get_pixel(13, 4), &Rgba([255, 255, 0, 255]));
        assert_eq!(image.get_pixel(14, 4), &Rgba([0, 255, 0, 255]));
    }

    #[test]
    fn unlinked_sockets_leave_a_gap_without_a_link() {
        let assets = SocketAssets {
            red: solid(8, 8, [255, 0, 0, 255]),
            green: solid(8, 8, [0, 255, 0, 255]),
            blue: solid(8, 8, [0, 0, 255, 255]),
            white: solid(8, 8, [255, 255, 255, 255]),
            link: solid(8, 8, [255, 255, 0, 255]),
        };
        let chain = SocketChain {
            sockets: vec![SocketColour::Red, SocketColour::Green],
            linked: false,
        };
        let image = compose(&chain, &assets);
        assert_eq!(image.get_pixel(9, 4), &Rgba([0, 0, 0, 0]));
    }
}
