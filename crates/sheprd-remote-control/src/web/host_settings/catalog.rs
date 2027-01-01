//! The allowlist doubles as the form definition for both native clients.
//! Only a switch or an exact option from this list can reach the writer.
//! In particular a custom theme can be a private path. Never echo it.
use serde::{Deserialize, Serialize};
use toml_edit::{DocumentMut, Item, Value};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum Scalar {
    Toggle(bool),
    Number(i64),
    Name(String),
}

impl Scalar {
    pub(super) fn into_toml(self) -> Value {
        match self {
            Self::Toggle(value) => Value::from(value),
            Self::Number(value) => Value::from(value),
            Self::Name(value) => Value::from(value),
        }
    }
}

#[derive(Serialize)]
struct Choice {
    value: Scalar,
    title: String,
}

#[derive(Serialize)]
pub(super) struct Field {
    pub(super) key: &'static str,
    page: &'static str,
    group: &'static str,
    title: &'static str,
    value: Option<Scalar>,
    options: Vec<Choice>,
}

impl Field {
    pub(super) fn accepts(&self, value: &Scalar) -> bool {
        if self.options.is_empty() {
            matches!(value, Scalar::Toggle(_))
        } else {
            self.options.iter().any(|choice| &choice.value == value)
        }
    }

    // Older layouts are tables. Changing a preset must keep their other keys.
    pub(super) fn storage_key(&self, doc: &DocumentMut) -> &'static str {
        if self.key == "layout" && doc.get("layout").is_some_and(Item::is_table_like) {
            "layout.mode"
        } else {
            self.key
        }
    }

    fn load(&mut self, doc: &DocumentMut) {
        let Some(item) = self
            .storage_key(doc)
            .split('.')
            .try_fold(doc.as_item(), Item::get)
        else {
            if self.key == "edge_rail" && implicit_rail(doc) {
                self.value = Some(Scalar::Toggle(true));
            }
            return;
        };
        let name_value = match (self.key, item.as_str()) {
            ("status_icons", Some("rail")) => Some("outline"),
            ("status_icons", Some("wave-check")) => Some("wave"),
            ("status_icons", Some("dense-braille")) => Some("braille"),
            (_, value) => value,
        };
        self.value = match self.value {
            Some(Scalar::Toggle(_)) => item.as_bool().map(Scalar::Toggle),
            Some(Scalar::Number(_)) => item
                .as_integer()
                .or_else(|| {
                    let number = item.as_float()?;
                    (number.fract() == 0.0 && (8.0..=48.0).contains(&number))
                        .then_some(number as i64)
                })
                .map(Scalar::Number),
            Some(Scalar::Name(_)) => self.options.iter().find_map(|choice| {
                if let Scalar::Name(name) = &choice.value
                    && name_value == Some(name.as_str())
                {
                    return Some(choice.value.clone());
                }
                None
            }),
            None => None,
        };
    }
}

type Control = (Scalar, Vec<Choice>);

fn toggle(default: bool) -> Control {
    (Scalar::Toggle(default), Vec::new())
}

fn names(default: &str, names: &[&str]) -> Control {
    let options = names
        .iter()
        .map(|name| {
            let title = match *name {
                "ia" => "iA Writer".into(),
                "imessage" => "Messages".into(),
                "opencode" => "OpenCode".into(),
                "light:Catppuccin Latte,dark:Catppuccin Mocha" => "System (Latte / Mocha)".into(),
                _ => {
                    let mut label = name.replace('-', " ");
                    if let Some(first) = label.get_mut(..1) {
                        first.make_ascii_uppercase();
                    }
                    label
                }
            };
            Choice {
                value: Scalar::Name((*name).into()),
                title,
            }
        })
        .collect();
    (Scalar::Name(default.into()), options)
}

fn numbers(default: i64, values: impl IntoIterator<Item = i64>, unit: &str, zero: &str) -> Control {
    let options = values
        .into_iter()
        .map(|n| Choice {
            value: Scalar::Number(n),
            title: if n == 0 {
                zero.into()
            } else {
                format!("{n}{unit}")
            },
        })
        .collect();
    (Scalar::Number(default), options)
}

pub(super) fn implicit_rail(doc: &DocumentMut) -> bool {
    doc.get("edge_rail").is_none() && doc.get("status_icons").and_then(Item::as_str) == Some("rail")
}

pub(super) fn fields(doc: &DocumentMut, fallback: super::Delivery) -> Vec<Field> {
    let mut fields = Vec::new();
    macro_rules! group {
        ($page:literal, $group:literal, $($key:literal => $title:literal, $control:expr;)+) => {
            $(
                let (default, options) = $control;
                let mut field = Field {
                    key: $key, page: $page, group: $group, title: $title,
                    value: Some(default), options,
                };
                field.load(doc);
                fields.push(field);
            )+
        };
    }
    group!("General", "Workspaces",
        "show_listening_ports" => "Show listening ports", toggle(true);
    );
    group!("General", "Terminal",
        "smooth_scroll" => "Smooth scrolling", toggle(true);
        "keep_selection_after_copy" => "Keep selection after copying", toggle(true);
    );
    group!("Chat", "Agents",
        "chat.auto_convert" => "Open new agents as chats", toggle(false);
        "chat.auto_rename_spaces" => "Auto-rename spaces", toggle(false);
        "chat.sleep_after" => "Freeze idle agents after", numbers(30, [0,5,10,15,30,45,60,90,120,240,480,1440], " min", "Never");
    );
    group!("Chat", "Layout",
        "chat.layout" => "Chat layout", names("timeline", &["timeline","bubbles","terminal","document","cards","imessage","ia","opencode"]);
        "chat.max_width" => "Chat width", numbers(800, [0, 480, 640, 720, 800, 960, 1024, 1200, 1440, 1600], " px", "Full width");
        "chat.glide" => "Smooth chat scrolling", toggle(false);
        "chat.rail_starts_open" => "Open right pane by default", toggle(true);
    );
    group!("Chat", "Code blocks",
        "chat.wrap_code" => "Wrap code", toggle(false);
        "chat.code_line_numbers" => "Number code lines", toggle(false);
        "chat.code_stripes" => "Alternate line colors", toggle(false);
    );
    group!("Chat", "Messages",
        "chat.message_effects" => "Message effects", toggle(true);
        "chat.long_paste_as_file" => "Attach long pastes as files", toggle(true);
        "chat.long_message_as_file" => "Show long messages as files", toggle(true);
        "chat.usage_suggestions" => "Choose agents by plan usage", toggle(true);
    );
    group!("Notifications", "Desktop alerts",
        "notifications.delivery" => "Delivery", names(fallback.name(), &["system","app","off"]);
        "notifications.finished" => "Notify when agents finish", toggle(true);
        "notifications.delay_seconds" => "Delay", numbers(1, [0,1,2,3,5,10,15,30,60,120,300], " sec", "None");
    );
    group!("Sound", "Agent sounds",
        "sound.enabled" => "Play sounds", toggle(true);
        "sound.theme" => "Sound theme", names("classic", &["classic","orc","duck","arcade"]);
        "sound.volume" => "Volume", numbers(50, (0..=100).step_by(5), "%", "Silent");
    );
    group!("Sound", "Terminal bell",
        "bell.sound" => "Play system alert", toggle(false);
        "bell.attention" => "Request attention", toggle(true);
    );
    group!("Theme", "Appearance",
        "theme" => "Theme", names("Default", &["Default","light:Catppuccin Latte,dark:Catppuccin Mocha","Nord","Dracula","Catppuccin Mocha","Catppuccin Latte","GitHub Dark Default","GitHub Light Default","Gruvbox Dark","Gruvbox Light"]);
        "contrast" => "Contrast", names("standard", &["standard","high"]);
    );
    group!("Fonts", "Text size",
        "terminal.size" => "Terminal", numbers(14, 8..=48, " px", "");
        "ui.size" => "Interface", numbers(12, 8..=48, " px", "");
        "sidebar.size" => "Sidebar", numbers(12, 8..=48, " px", "");
        "tabs.size" => "Tabs", numbers(12, 8..=48, " px", "");
    );
    group!("Sidebar", "Layout",
        "layout" => "Layout preset", names("normal", &["normal","compact","comfortable","normal-rounded","compact-rounded","comfortable-rounded","superset","orca","minimal","devices"]);
        "show_agents" => "Show agents", toggle(true);
        "agents_placement" => "Agents placement", names("panel", &["panel","nested"]);
        "show_agents_header" => "Show agents header", toggle(true);
        "show_sidebar_search" => "Show search", toggle(true);
        "show_repository_icons" => "Show repository icons", toggle(true);
        "show_device_icons" => "Show device icons", toggle(true);
    );
    group!("Sidebar", "Computers",
        "sidebar_load" => "Host load", names("compact", &["compact","detailed"]);
        "show_sidebar_disk_space" => "Show disk space", toggle(false);
        "show_sidebar_gpu_load" => "Show GPU and video memory", toggle(false);
    );
    group!("Tabs & Panes", "Layout",
        "tab_layout" => "Tab layout", names("classic", &["classic","pills","outline","underline","cards","curved","stepped","compact"]);
        "header_layout" => "Header layout", names("one-row", &["one-row","two-rows"]);
        "tab_labels.agent_title" => "Show agent titles", toggle(false);
        "tab_labels.backend" => "Show terminal backend", toggle(false);
        "focus_follows_mouse" => "Focus follows mouse", toggle(true);
    );
    group!("Status Bar", "Visibility",
        "status_bar.show" => "Show status bar", toggle(true);
        "status_bar.usage" => "Plan usage", names("detailed", &["compact","detailed"]);
        "status_bar.hosts" => "Devices", toggle(true);
        "status_bar.device_tags" => "Device tags", toggle(true);
        "show_system_load" => "CPU and memory", toggle(true);
        "show_gpu_load" => "GPU and video memory", toggle(false);
        "show_disk_space" => "Disk space", toggle(false);
    );
    group!("Indicators", "Agent activity",
        "status_icons" => "Status icons", names("dots", &["dots","solid","outline","tiles","wave","braille","orca"]);
        "edge_rail" => "Edge rail", toggle(false);
        "power.still_motion" => "Stop animations", names("auto", &["auto","always","never"]);
    );
    group!("Labs", "Features",
        "features.acp_chats" => "Native agent chats", toggle(true);
        "features.agent_roles" => "Agent roles", toggle(false);
    );
    fields
}
