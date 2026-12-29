//! What a device tree says of a machine: its nodes, and what each depends on.

use std::collections::HashMap;

use anyhow::{Result, anyhow};
use dtoolkit::fdt::{Fdt, FdtNode};
use dtoolkit::{Node as _, Property as _, Tree as _};

/// Properties that list what a device depends on, as phandles with arguments, and the
/// property that tells how many arguments each takes.
const PROVIDERS: [(&str, &str); 7] = [
    ("clocks", "#clock-cells"),
    ("interconnects", "#interconnect-cells"),
    ("iommus", "#iommu-cells"),
    ("phys", "#phy-cells"),
    ("power-domains", "#power-domain-cells"),
    ("pwms", "#pwm-cells"),
    ("resets", "#reset-cells"),
];

/// Properties of a sound card, or of a link in it, that name its parts.
const SOUND_PARTS: [&str; 9] = [
    "audio-aux-devs",
    "aux-devs",
    "mediatek,adsp",
    "mediatek,hdmi-codec",
    "mediatek,headset-codec",
    "mediatek,platform",
    "rockchip,codec",
    "rockchip,cpu",
    "simple-audio-card,aux-devs",
];

pub struct Tree {
    nodes: Vec<Node>,
    by_phandle: HashMap<u32, usize>,
}

/// The devices that make a sound card.
#[derive(Default)]
pub struct SoundParts {
    pub devices: Vec<usize>,
    /// Those of them that turn the sound into what an output takes, but for those that the
    /// driver of the card finds by itself.
    pub codecs: Vec<usize>,
}

struct Node {
    /// Without its address.
    name: String,
    properties: HashMap<String, Vec<u8>>,
    parent: Option<usize>,
    children: Vec<usize>,
    /// Neither it nor what it is in is disabled.
    enabled: bool,
}

impl Tree {
    pub fn parse(blob: &[u8]) -> Result<Self> {
        let blob = Fdt::new(blob).map_err(|err| anyhow!("not a device tree: {err}"))?;
        let mut tree = Self {
            nodes: Vec::new(),
            by_phandle: HashMap::new(),
        };
        tree.add(blob.root(), None);
        Ok(tree)
    }

    fn add(&mut self, node: FdtNode<'_>, parent: Option<usize>) -> usize {
        let index = self.nodes.len();
        let properties: HashMap<_, _> = node
            .properties()
            .map(|property| (property.name().to_owned(), property.value().to_vec()))
            .collect();
        let status = properties.get("status").map(Vec::as_slice);
        let enabled = parent.is_none_or(|parent| self.nodes[parent].enabled)
            && matches!(status, None | Some(b"okay\0" | b"ok\0"));
        if let Some([phandle, ..]) = properties
            .get("phandle")
            .map(|value| cells(value))
            .as_deref()
        {
            self.by_phandle.insert(*phandle, index);
        }
        self.nodes.push(Node {
            name: node.name_without_address().to_owned(),
            properties,
            parent,
            children: Vec::new(),
            enabled,
        });
        for child in node.children() {
            let child = self.add(child, Some(index));
            self.nodes[index].children.push(child);
        }
        index
    }

    /// The machine's name.
    pub fn model(&self) -> String {
        self.strings(0, "model").concat()
    }

    /// The identifiers of the device `node`, the most precise first; those of the machine
    /// for the root.
    pub fn compatible(&self, node: usize) -> Vec<&str> {
        self.strings(node, "compatible")
    }

    pub fn name(&self, node: usize) -> &str {
        &self.nodes[node].name
    }

    /// The devices in use, but for the machine itself.
    pub fn devices(&self) -> impl Iterator<Item = usize> {
        (1..self.nodes.len())
            .filter(|&node| self.nodes[node].enabled && !self.compatible(node).is_empty())
    }

    /// The devices in use that `node` works only with: the bus it is on, and what gives it
    /// power, clocks and the like. With `linked`, those at the other end of its video links
    /// too.
    pub fn needs(&self, node: usize, linked: bool) -> Vec<usize> {
        let mut found: Vec<usize> = self.nodes[node].parent.into_iter().collect();
        for (name, value) in &self.nodes[node].properties {
            if let Some((_, size)) = PROVIDERS.iter().find(|(provider, _)| provider == name) {
                found.extend(self.providers(value, size));
            } else if name.ends_with("-supply")
                || matches!(
                    name.as_str(),
                    "backlight" | "ddc" | "ddc-i2c-bus" | "extcon"
                )
                || is_pins(name)
            {
                found.extend(
                    cells(value)
                        .first()
                        .and_then(|phandle| self.by_phandle.get(phandle)),
                );
            }
        }
        if linked {
            self.add_linked(node, &mut found);
        }
        let mut devices = self.devices_of(&found);
        devices.sort_unstable();
        devices.dedup();
        devices
    }

    /// The nodes that `value` lists as phandles, each with the number of arguments that its
    /// property `size` gives.
    fn providers(&self, value: &[u8], size: &str) -> Vec<usize> {
        let cells = cells(value);
        let mut found = Vec::new();
        let mut rest = cells.as_slice();
        while let Some((phandle, arguments)) = rest.split_first() {
            let Some(&provider) = self.by_phandle.get(phandle) else {
                break;
            };
            found.push(provider);
            let count = self.nodes[provider].properties.get(size);
            let count = count.and_then(|value| self::cells(value).first().copied());
            rest = arguments
                .get(count.unwrap_or(0) as usize..)
                .unwrap_or_default();
        }
        found
    }

    /// The parts of the sound card `node`.
    pub fn sound_parts(&self, node: usize) -> SoundParts {
        let mut parts = SoundParts::default();
        self.add_sound_parts(node, &mut parts);
        for found in [&mut parts.devices, &mut parts.codecs] {
            found.sort_unstable();
            found.dedup();
        }
        parts
    }

    fn add_sound_parts(&self, node: usize, parts: &mut SoundParts) {
        for (name, value) in &self.nodes[node].properties {
            let found = match name.as_str() {
                "sound-dai" => self.providers(value, "#sound-dai-cells"),
                "dais" => {
                    let ports = self.providers(value, "");
                    let mut codecs = Vec::new();
                    for &port in &ports {
                        self.add_linked(port, &mut codecs);
                    }
                    parts.codecs.extend(self.devices_of(&codecs));
                    codecs.into_iter().chain(ports).collect()
                }
                name if SOUND_PARTS.contains(&name) => self.providers(value, ""),
                _ => continue,
            };
            let found = self.devices_of(&found);
            if name == "sound-dai" && self.is_codec(node) {
                parts.codecs.extend(&found);
            }
            parts.devices.extend(found);
        }
        for &child in &self.nodes[node].children {
            if self.nodes[child].enabled {
                self.add_sound_parts(child, parts);
            }
        }
    }

    /// Whether `node`, in a sound card, is the end of a link that converts the sound.
    fn is_codec(&self, node: usize) -> bool {
        let name = self.name(node);
        let name = name.rsplit_once(',').map_or(name, |(_, name)| name);
        name.starts_with("codec")
    }

    fn devices_of(&self, nodes: &[usize]) -> Vec<usize> {
        let devices = nodes.iter().filter_map(|&node| self.device_of(node));
        devices.collect()
    }

    /// Whether a device in use is at the other end of a video link of `node`.
    pub fn is_linked(&self, node: usize) -> bool {
        let mut found = Vec::new();
        self.add_linked(node, &mut found);
        found.into_iter().any(|end| self.device_of(end).is_some())
    }

    /// The firmware that the parts of `node` ask for by name.
    pub fn firmware(&self, node: usize) -> Vec<&str> {
        let parts = self.nodes[node].children.iter();
        parts
            .filter(|&&part| self.nodes[part].enabled)
            .flat_map(|&part| self.strings(part, "firmware-name"))
            .collect()
    }

    /// The firmware that all the devices in use ask for by name.
    pub fn all_firmware(&self) -> Vec<&str> {
        let nodes = (0..self.nodes.len()).filter(|&node| self.nodes[node].enabled);
        nodes
            .flat_map(|node| self.strings(node, "firmware-name"))
            .collect()
    }

    fn add_linked(&self, node: usize, found: &mut Vec<usize>) {
        for &child in &self.nodes[node].children {
            if !matches!(self.name(child), "ports" | "port" | "endpoint") {
                continue;
            }
            let end = self.nodes[child].properties.get("remote-endpoint");
            let end = end.and_then(|value| cells(value).first().copied());
            found.extend(end.and_then(|phandle| self.by_phandle.get(&phandle)));
            self.add_linked(child, found);
        }
    }

    /// The device that `node` describes or is a part of, if it is in use.
    fn device_of(&self, node: usize) -> Option<usize> {
        let mut at = Some(node).filter(|&node| self.nodes[node].enabled);
        while let Some(node) = at.filter(|&node| self.compatible(node).is_empty()) {
            at = self.nodes[node].parent;
        }
        at.filter(|&node| node != 0)
    }

    pub fn has(&self, node: usize, property: &str) -> bool {
        self.nodes[node].properties.contains_key(property)
    }

    /// The texts of `property`, none if `node` lacks it.
    pub fn strings(&self, node: usize, property: &str) -> Vec<&str> {
        let value = self.nodes[node].properties.get(property);
        value
            .and_then(|value| str::from_utf8(value).ok())
            .into_iter()
            .flat_map(|value| value.split_terminator('\0'))
            .collect()
    }
}

/// Whether the property `name` gives a state of a device's pins, as in `pinctrl-0`.
fn is_pins(name: &str) -> bool {
    name.strip_prefix("pinctrl-")
        .is_some_and(|state| state.parse::<u32>().is_ok())
}

fn cells(value: &[u8]) -> Vec<u32> {
    let (cells, _) = value.as_chunks();
    cells.iter().map(|cell| u32::from_be_bytes(*cell)).collect()
}
