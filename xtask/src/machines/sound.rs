//! The sound cards of a machine: whether their parts have a driver, and whether the sound
//! server has a profile with which it switches between speakers and headphones by itself.

use std::collections::BTreeSet;

use super::Needs;
use super::kernel::Kernel;
use super::tree::Tree;
use super::ucm::{self, Profiles};

/// How the driver of a sound card names it, which its profile is looked for by.
struct Naming {
    compatible: &'static str,
    /// The properties that give its name, the first one before the others.
    names: &'static [&'static str],
    /// Its name without them. By default, the end of its identifier, after the maker.
    default: Option<&'static str>,
    /// The name of its driver. By default, the name of the card.
    driver: Option<&'static str>,
}

const fn naming(
    compatible: &'static str,
    names: &'static [&'static str],
    driver: Option<&'static str>,
) -> Naming {
    Naming {
        compatible,
        names,
        default: None,
        driver,
    }
}

const fn mt8186(compatible: &'static str, default: &'static str) -> Naming {
    Naming {
        compatible,
        names: MODEL,
        default: Some(default),
        driver: None,
    }
}

const MODEL: &[&str] = &["model", "qcom,model"];

/// From the drivers in `sound/soc` of Linux: `snd_soc_of_parse_card_name` reads the name, and
/// the driver may set `driver_name`.
const NAMINGS: [Naming; 27] = [
    naming("amlogic,axg-sound-card", MODEL, Some("axg-sound-card")),
    naming("amlogic,gx-sound-card", MODEL, Some("gx-sound-card")),
    naming("brcm,bcm2711-hdmi0", &[], Some("vc4-hdmi")),
    naming("audio-graph-card", &["label"], None),
    naming("audio-graph-card2", &["label"], None),
    naming("google,sc7180-coachz", MODEL, Some("SC7180")),
    naming("google,sc7180-trogdor", MODEL, Some("SC7180")),
    naming("mediatek,mt8183_da7219_max98357", &[], None),
    naming("mediatek,mt8183_da7219_rt1015", &[], None),
    naming("mediatek,mt8183_da7219_rt1015p", &[], None),
    naming("mediatek,mt8183_mt6358_ts3a227_max98357", &[], None),
    naming("mediatek,mt8183_mt6358_ts3a227_max98357b", &[], None),
    naming("mediatek,mt8183_mt6358_ts3a227_rt1015", &[], None),
    naming("mediatek,mt8183_mt6358_ts3a227_rt1015p", &[], None),
    mt8186(
        "mediatek,mt8186-mt6366-rt1019-rt5682s-sound",
        "mt8186_rt1019_rt5682s",
    ),
    mt8186("mediatek,mt8186-mt6366-rt5650-sound", "mt8186_rt5650"),
    mt8186(
        "mediatek,mt8186-mt6366-rt5682s-max98360-sound",
        "mt8186_rt5682s_max98360",
    ),
    naming("qcom,apq8016-sbc-sndcard", MODEL, None),
    naming("qcom,apq8096-sndcard", MODEL, Some("apq8096")),
    naming("qcom,msm8916-qdsp6-sndcard", MODEL, None),
    naming("qcom,qrb2210-sndcard", MODEL, Some("qcm2290")),
    naming("qcom,sc8280xp-sndcard", MODEL, Some("sc8280xp")),
    naming("qcom,sdm845-sndcard", MODEL, Some("sdm845")),
    naming("qcom,sm8250-sndcard", MODEL, Some("sm8250")),
    naming("qcom,x1e80100-sndcard", MODEL, Some("x1e80100")),
    naming("rockchip,rk3399-gru-sound", &[], None),
    naming(
        "simple-audio-card",
        &["label", "simple-audio-card,name"],
        Some("simple-card"),
    ),
];

/// The parts that play on a screen or on a digital output, for which nothing has to be
/// switched, by a part of their identifier.
const DIGITAL: [&str; 5] = ["hdmi", "displayport", "-dp", "spdif-dit", "cdn-dp"];

/// The parts that only pass the sound on, only record it, or are for phone calls.
const NO_OUTPUT: [&str; 4] = ["amlogic,aiu", "toacodec", "dmic-codec", "linux,bt-sco"];

/// What a sound card can be expected to play, the best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Sound {
    Switched,
    OneOutput,
    NoJack,
    Digital,
    NoProfile,
    Incomplete,
    DigitalIncomplete,
}

impl Sound {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Switched => "Speakers and headphones, and the jack switches between them",
            Self::OneOutput => "One kind of analog output, with a profile",
            Self::NoJack => "Speakers and headphones, without a jack that the profile knows",
            Self::NoProfile => "Without a profile",
            Self::Incomplete => "Without a driver or the firmware of a part",
            Self::Digital => "Only HDMI, DisplayPort or S/PDIF, which need no profile",
            Self::DigitalIncomplete => "Only HDMI or S/PDIF, without a driver of a part",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    /// The names of its driver and of itself, which its profile is looked for by.
    pub driver: String,
    pub name: String,
    pub sound: Sound,
    /// What the device tree says that it plays on.
    pub outputs: Vec<&'static str>,
    pub missing: BTreeSet<String>,
}

/// The sound card of a machine that can be expected to play the best.
pub fn best_card(tree: &Tree, kernel: &Kernel, profiles: &Profiles) -> Option<Card> {
    tree.devices()
        .filter_map(|node| {
            let compatible = tree.compatible(node);
            let naming = compatible
                .iter()
                .find_map(|&id| NAMINGS.iter().find(|naming| naming.compatible == id))?;
            Card::read(tree, kernel, profiles, node, naming)
        })
        .min_by_key(|card| card.sound)
}

impl Card {
    /// Reads the card `node`, if it plays anything.
    fn read(
        tree: &Tree,
        kernel: &Kernel,
        profiles: &Profiles,
        node: usize,
        naming: &Naming,
    ) -> Option<Self> {
        let parts = tree.sound_parts(node);
        let is = |part: usize, of: &[&str]| {
            let compatible = tree.compatible(part);
            let mut names = compatible.iter();
            names.any(|id| of.iter().any(|&name| id.contains(name)))
        };
        let mut codecs = parts.codecs.clone();
        codecs.retain(|&part| !is(part, &NO_OUTPUT));
        // Some drivers find the codecs by themselves, among them those of the speakers.
        if codecs.is_empty() && !parts.codecs.is_empty() {
            return None;
        }
        let digital = is(node, &DIGITAL)
            || !codecs.is_empty() && codecs.iter().all(|&part| is(part, &DIGITAL));

        let (driver, name) = naming.names(tree, node);
        let mut needs = Needs::default();
        let mut devices = parts.devices;
        devices.push(node);
        let met = needs.follow(tree, kernel, devices, false);
        let mut firmware: Vec<_> = met
            .iter()
            .flat_map(|&part| tree.strings(part, "firmware-name"))
            .map(str::to_owned)
            .collect();
        if met
            .iter()
            .any(|&part| tree.compatible(part).contains(&"qcom,q6apm"))
        {
            firmware.push(format!("qcom/{driver}/{name}-tplg.bin"));
        }
        firmware.retain(|name| !kernel.has_firmware(name));
        needs.missing.extend(firmware);

        let outputs = outputs(tree, node, &name);
        let has_headphones = outputs.is_empty() || outputs.contains(&"headphones");
        let generic = GENERIC.contains(&naming.compatible);
        let has_jack = !generic || HEADPHONES_DETECTION.iter().any(|name| tree.has(node, name));
        // These have switches on the way to HDMI too.
        let routed = naming.compatible.starts_with("amlogic,");
        let sound = if !needs.missing.is_empty() {
            if digital {
                Sound::DigitalIncomplete
            } else {
                Sound::Incomplete
            }
        } else if digital && !routed {
            Sound::Digital
        } else {
            match profiles.find(&driver, &name) {
                None => Sound::NoProfile,
                Some(profile) if !(profile.speakers && profile.headphones && has_headphones) => {
                    Sound::OneOutput
                }
                Some(profile) if profile.jack && has_jack => Sound::Switched,
                Some(_) => Sound::NoJack,
            }
        };
        Some(Self {
            driver: ucm::driver_field(&driver),
            name,
            sound,
            outputs,
            missing: needs.missing,
        })
    }
}

/// The cards that the device tree describes whole.
const GENERIC: [&str; 3] = ["audio-graph-card", "audio-graph-card2", "simple-audio-card"];

/// The properties with which a generic card makes the control of its headphone jack.
const HEADPHONES_DETECTION: [&str; 4] = [
    "hp-det-gpio",
    "hp-det-gpios",
    "simple-audio-card,hp-det-gpio",
    "simple-audio-card,hp-det-gpios",
];

impl Naming {
    /// The names that the driver gives to itself and to the card `node`.
    fn names(&self, tree: &Tree, node: usize) -> (String, String) {
        let mut names = self.names.iter();
        let name = names.find_map(|property| tree.strings(node, property).first().copied());
        let name = name.or(self.default).unwrap_or_else(|| {
            let id = self.compatible;
            id.split_once(',').map_or(id, |(_, id)| id)
        });
        // Then the signal processor plays the sound, with a driver of its own.
        let name = if tree.has(node, "mediatek,adsp") {
            format!("sof-{name}")
        } else {
            name.to_owned()
        };
        let driver = self.driver.map_or_else(|| name.clone(), str::to_owned);
        (driver, name)
    }
}

/// What the card `node` plays on, by the names in its device tree and by its own, `name`.
fn outputs(tree: &Tree, node: usize, name: &str) -> Vec<&'static str> {
    let properties = [
        "audio-routing",
        "audio-widgets",
        "routing",
        "simple-audio-card,routing",
        "simple-audio-card,widgets",
        "widgets",
    ];
    let mut names: Vec<_> = properties
        .iter()
        .flat_map(|property| tree.strings(node, property))
        .chain([name])
        .map(str::to_ascii_lowercase)
        .collect();
    if tree.has(node, "mediatek,headset-codec") {
        names.push("headphones".to_owned());
    }
    // A name may be that of the amplifier of the speakers.
    let outputs: [(_, &[&str]); 3] = [
        (
            "speakers",
            &["speaker", "spk", "max98357", "rt1015", "rt1019"],
        ),
        ("headphones", &["headphone", "hph"]),
        ("line out", &["line out", "lineout"]),
    ];
    outputs
        .into_iter()
        .filter(|(_, words)| {
            let mut names = names.iter();
            names.any(|name| words.iter().any(|word| name.contains(word)))
        })
        .map(|(output, _)| output)
        .collect()
}
