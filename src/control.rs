//! Pesan kontrol scrcpy (PC -> HP), format big-endian sesuai ControlMessageReader server v5.1.
pub const ACTION_DOWN: u8 = 0;
pub const ACTION_UP: u8 = 1;
pub const ACTION_MOVE: u8 = 2;

/// Penunjuk mouse (sama seperti scrcpy: id -1).
const POINTER_MOUSE: i64 = -1;

pub const KEY_HOME: i32 = 3;
#[allow(dead_code)]
pub const KEY_BACK: i32 = 4;
pub const KEY_POWER: i32 = 26;
pub const KEY_APP_SWITCH: i32 = 187;

/// type 2: [type][action][pointer_id i64][x i32][y i32][w u16][h u16][pressure u16][action_button i32][buttons i32] = 32 byte
pub fn touch(action: u8, x: i32, y: i32, w: u16, h: u16) -> Vec<u8> {
    let (pressure, buttons): (u16, i32) = if action == ACTION_UP { (0, 0) } else { (0xffff, 1) };
    let mut v = Vec::with_capacity(32);
    v.push(2);
    v.push(action);
    v.extend_from_slice(&POINTER_MOUSE.to_be_bytes());
    v.extend_from_slice(&x.to_be_bytes());
    v.extend_from_slice(&y.to_be_bytes());
    v.extend_from_slice(&w.to_be_bytes());
    v.extend_from_slice(&h.to_be_bytes());
    v.extend_from_slice(&pressure.to_be_bytes());
    v.extend_from_slice(&1i32.to_be_bytes()); // action_button: tombol utama
    v.extend_from_slice(&buttons.to_be_bytes());
    v
}

/// type 3: [type][x i32][y i32][w u16][h u16][hscroll i16][vscroll i16][buttons i32] = 21 byte; scroll berkisar -16..16.
pub fn scroll(x: i32, y: i32, w: u16, h: u16, hscroll: f32, vscroll: f32) -> Vec<u8> {
    let fix = |v: f32| ((v / 16.0).clamp(-1.0, 1.0) * 32767.0) as i16;
    let mut v = Vec::with_capacity(21);
    v.push(3);
    v.extend_from_slice(&x.to_be_bytes());
    v.extend_from_slice(&y.to_be_bytes());
    v.extend_from_slice(&w.to_be_bytes());
    v.extend_from_slice(&h.to_be_bytes());
    v.extend_from_slice(&fix(hscroll).to_be_bytes());
    v.extend_from_slice(&fix(vscroll).to_be_bytes());
    v.extend_from_slice(&0i32.to_be_bytes());
    v
}

/// type 0: [type][action][keycode i32][repeat i32][metastate i32] = 14 byte
pub fn key(action: u8, keycode: i32, repeat: i32) -> Vec<u8> {
    let mut v = Vec::with_capacity(14);
    v.push(0);
    v.push(action);
    v.extend_from_slice(&keycode.to_be_bytes());
    v.extend_from_slice(&repeat.to_be_bytes());
    v.extend_from_slice(&0i32.to_be_bytes());
    v
}

/// type 1: [type][len u32][utf-8]; server menerima maksimal 300 karakter.
pub fn text(s: &str) -> Vec<u8> {
    let s: String = s.chars().filter(|c| !c.is_control()).take(300).collect();
    let mut v = Vec::with_capacity(5 + s.len());
    v.push(1);
    v.extend_from_slice(&(s.len() as u32).to_be_bytes());
    v.extend_from_slice(s.as_bytes());
    v
}

/// type 4: tombol Back (atau nyalakan layar bila mati)
pub fn back_or_screen_on(action: u8) -> Vec<u8> {
    vec![4, action]
}

/// type 17: minta HP membuat keyframe baru (dipakai setelah SepScreen melompati frame yang tertunda)
pub fn reset_video() -> Vec<u8> {
    vec![17]
}

/// type 5 = buka panel notifikasi, 7 = tutup semua panel
pub fn simple(kind: u8) -> Vec<u8> {
    vec![kind]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touch_layout() {
        let m = touch(ACTION_DOWN, 100, 200, 720, 1560);
        assert_eq!(m.len(), 32);
        assert_eq!(&m[..2], &[2, 0]);
        assert_eq!(&m[2..10], &[0xff; 8]); // pointer id -1
        assert_eq!(&m[10..14], &100i32.to_be_bytes());
        assert_eq!(&m[14..18], &200i32.to_be_bytes());
        assert_eq!(&m[18..20], &720u16.to_be_bytes());
        assert_eq!(&m[20..22], &1560u16.to_be_bytes());
        assert_eq!(&m[22..24], &[0xff, 0xff]); // tekanan penuh
        assert_eq!(touch(ACTION_UP, 1, 1, 1, 1)[22..24], [0, 0]);
    }

    #[test]
    fn other_layouts() {
        assert_eq!(scroll(1, 2, 3, 4, 0.0, -16.0).len(), 21);
        assert_eq!(&scroll(0, 0, 1, 1, 0.0, 16.0)[15..17], &32767i16.to_be_bytes());
        assert_eq!(key(ACTION_DOWN, KEY_BACK, 0).len(), 14);
        let t = text("a\nb");
        assert_eq!(&t[..5], &[1, 0, 0, 0, 2]);
        assert_eq!(&t[5..], b"ab");
        assert_eq!(back_or_screen_on(ACTION_UP), vec![4, 1]);
        assert_eq!(reset_video(), vec![17]);
    }
}
