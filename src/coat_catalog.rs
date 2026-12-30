//! 桌面与网页只内置默认猫。菜单名称、色点和摘要不包含可绘制的品种包。
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coat {
    pub kind: u8,
    pub fur: u32, pub light: u32, pub shade: u32, pub stripe: u32,
    pub bib: u32, pub ink: u32, pub iris: u32, pub inner: u32,
    pub torso: f32, pub leg: f32, pub ear_width: f32, pub ear_height: f32,
}

const DEFAULT: Coat = Coat {
    kind: 0,
    fur: 0xffb754, light: 0xffda76, shade: 0xed8840, stripe: 0xd9632d,
    bib: 0xfffbee, ink: 0x432734, iris: 0x278995, inner: 0xff9b9a,
    torso: 20., leg: 12., ear_width: 1., ear_height: 1.,
};

pub struct Entry {
    pub name: &'static str,
    pub swatch: u32,
    pub sha256: &'static str,
}

// 下标写入 ini，也作为网页选色编号。新增品种只追加。
pub const COATS: [Entry; 14] = [
    Entry { name: "橘白虎斑", swatch: 0xffb754, sha256: "" },
    Entry { name: "玄猫", swatch: 0x393444, sha256: "3140df0989cab4b8cf1b99375331700a285e86a82ab5a5e9faeb28403de04bb9" },
    Entry { name: "英短蓝猫", swatch: 0x8496b1, sha256: "62cfa8d3891e072050e1861a7d28d277b11a442cf38684f7f31dd88911ea969a" },
    Entry { name: "暹罗", swatch: 0xefd3ae, sha256: "670967b1278b974ada0be93fa4cd53a2d1fd25b55659939506ae62c3ea157d2e" },
    Entry { name: "三花", swatch: 0xfff6df, sha256: "ed8079a46bba141801e7b07392408684f270e379a9dfd76267511779b00dda1e" },
    Entry { name: "银渐层", swatch: 0xc5cbd1, sha256: "488e93f7e460c4236b8880a70608105e984e5d5a45f6481f7af859fab2ae10fa" },
    Entry { name: "布偶", swatch: 0xf4eadf, sha256: "bb94757a81f7aad19b53b8f1a82e74fabf409d0ffb8c9e2890adfa4e01268353" },
    Entry { name: "狸花猫", swatch: 0xb8895c, sha256: "83f034b6f3111ebe6d485cd31de10a879eb1e1d541e56fa30fd191f2cfae368a" },
    Entry { name: "缅因猫", swatch: 0x626777, sha256: "388c94240151c0e097738e00d009bab30db7de7dddca2e278d2d852a1428a473" },
    Entry { name: "金渐层", swatch: 0xf6ab42, sha256: "0ce220f2b1ddf521e188e378e9bf362f096c64da4753ba0248bd6fb957492ce7" },
    Entry { name: "德文卷毛猫", swatch: 0xb5a3b8, sha256: "a57b8a2b32135fb2f1b0d319e67c3cb44e20e1c320bccd34436f9342e48f84b0" },
    Entry { name: "阿比西尼亚猫", swatch: 0xc8753e, sha256: "2b6fb764d4514780e0c4a44959ddf11c43c94ad4fd6415ea1b1fb08e89026b4f" },
    Entry { name: "曼基康", swatch: 0xe5d6c7, sha256: "bacbfaf01b2cea5e7ee880b311077b06eea2791cd00b41db22764d9251c6571a" },
    Entry { name: "奶牛猫", swatch: 0x30313d, sha256: "99830a1fc40edc33ffff6d22986cbe4cc23b19f7b25578bf881161004b756941" },
];

static LOADED: [OnceLock<Coat>; COATS.len()] = [const { OnceLock::new() }; COATS.len()];

pub fn loaded(id: i32) -> Option<&'static Coat> {
    if id == 0 { Some(&DEFAULT) } else { LOADED.get(id as usize)?.get() }
}

pub fn coat(id: i32) -> &'static Coat {
    loaded(id).unwrap_or(&DEFAULT)
}

pub const MAX_PACK: usize = 128;

// 只接受有界整数和 RGB，不从分包加载代码、路径或 URL。
pub fn parse(id: u8, data: &[u8]) -> Option<Coat> {
    if id == 0 || data.len() > MAX_PACK { return None; }
    let entry = COATS.get(id as usize)?;
    let mut parts = std::str::from_utf8(data).ok()?.strip_suffix('\n')?.split(' ');
    if parts.next()? != "MeowCoat/1" || parts.next()? != id.to_string() { return None; }
    let mut color = || {
        let hex = parts.next()?;
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) { return None; }
        u32::from_str_radix(hex,16).ok()
    };
    let fur = color()?;
    if fur != entry.swatch { return None; }
    let (light,shade,stripe,bib,ink,iris,inner) = (color()?,color()?,color()?,color()?,color()?,color()?,color()?);
    let mut number = |min: u8, max: u8| {
        let n = parts.next()?.parse::<u8>().ok()?;
        (min..=max).contains(&n).then_some(n as f32)
    };
    let result = Coat {
        kind: id, fur, light, shade, stripe, bib, ink, iris, inner,
        torso: number(170,230)?/10., leg: number(100,140)?/10.,
        ear_width: number(80,135)?/100., ear_height: number(80,125)?/100.,
    };
    parts.next().is_none().then_some(result)
}

// 调用方先校验完整文件摘要。网页的画板和首屏预览共用同一个 WASM 实例。
pub fn register(coat: Coat) -> bool {
    let Some(slot) = LOADED.get(coat.kind as usize) else { return false };
    coat.kind != 0 && *slot.get_or_init(|| coat) == coat
}

#[cfg(test)]
pub const PACKS: [&[u8]; COATS.len()] = [
    b"",
    include_bytes!("../coats/v1/1.txt"),
    include_bytes!("../coats/v1/2.txt"),
    include_bytes!("../coats/v1/3.txt"),
    include_bytes!("../coats/v1/4.txt"),
    include_bytes!("../coats/v1/5.txt"),
    include_bytes!("../coats/v1/6.txt"),
    include_bytes!("../coats/v1/7.txt"),
    include_bytes!("../coats/v1/8.txt"),
    include_bytes!("../coats/v1/9.txt"),
    include_bytes!("../coats/v1/10.txt"),
    include_bytes!("../coats/v1/11.txt"),
    include_bytes!("../coats/v1/12.txt"),
    include_bytes!("../coats/v1/13.txt"),
];

#[cfg(test)]
pub fn fixture(id: usize) -> &'static Coat {
    if id != 0 { assert!(register(parse(id as u8, PACKS[id]).unwrap())); }
    loaded(id as i32).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_ids_colors_and_dimensions_are_bounded() {
        for i in 1..COATS.len() {
            assert_eq!(fixture(i).kind as usize, i);
            assert!(parse((i-1) as u8,PACKS[i]).is_none());
            let raw = std::str::from_utf8(PACKS[i]).unwrap();
            assert!(parse(i as u8,raw.trim().as_bytes()).is_none());
            assert!(parse(i as u8,format!("{} 100\n",raw.trim()).as_bytes()).is_none());
            let (prefix,_) = raw.rsplit_once(' ').unwrap();
            assert!(parse(i as u8,format!("{prefix} 255\n").as_bytes()).is_none());
        }
        assert!(parse(250,PACKS[1]).is_none());
        assert!(parse(1,&[b'a';MAX_PACK+1]).is_none());
    }
}
