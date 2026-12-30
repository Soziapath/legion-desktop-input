use crate::{Event, Pad};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

type Buttons = BTreeSet<&'static str>;

const AXES: [&str; 4] = ["lx", "ly", "rx", "ry"];
const COMBO_GRACE: f64 = 0.06;
const CONTROLS: &[&str] = &[
    "a", "b", "x", "y", "lb", "rb", "lt", "rt", "r3", "left", "right", "up", "down", "start", "y1",
    "y2",
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    deadzone: f64,
    acceleration: f64,
    #[serde(default)]
    modifiers: BTreeMap<String, String>,
    layers: BTreeMap<String, Layer>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Layer {
    buttons: BTreeMap<String, Binding>,
    axes: BTreeMap<String, Axis>,
    combos: Option<Vec<Combo>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Combo {
    buttons: BTreeSet<String>,
    binding: Binding,
}

#[derive(Clone, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Binding {
    Key { key: u16 },
    Action { action: Value },
    Command { command: String },
    Disabled { disabled: bool },
}

impl Binding {
    fn validate(&self) -> Result<(), String> {
        match self {
            Self::Key { key } if !matches!(key, 1..=248 | 272..=276) => {
                Err(format!("unsupported key code {key}"))
            }
            Self::Action { action }
                if action.as_str().is_none_or(|name| name.is_empty())
                    && !action.as_object().is_some_and(|value| {
                        value.len() == 1 && value.values().all(Value::is_object)
                    }) =>
            {
                Err("an action needs a name or an object containing a single Niri action".into())
            }
            Self::Command { command } if command.is_empty() => {
                Err("command name cannot be empty".into())
            }
            Self::Disabled { disabled: false } => Err("disabled must be true".into()),
            _ => Ok(()),
        }
    }

    fn emit(&self, pressed: bool, keys: &mut BTreeSet<u16>, events: &mut Vec<Event>) {
        match self {
            Self::Key { key } if pressed => {
                keys.insert(*key);
            }
            Self::Action { action } if pressed => {
                let action = match action.as_str() {
                    Some(name) => json!({ (name): {} }),
                    None => action.clone(),
                };
                events.push(Event::Action(action));
            }
            Self::Command { command } if pressed => events.push(Event::Command(command.clone())),
            _ => {}
        }
    }
}

fn default_threshold() -> f64 {
    0.65
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Axis {
    Relative {
        relative: u16,
        sensitivity: f64,
    },
    Directional {
        #[serde(default)]
        negative: Option<Binding>,
        #[serde(default)]
        positive: Option<Binding>,
        #[serde(default = "default_threshold")]
        threshold: f64,
        #[serde(default)]
        repeat_hz: f64,
    },
    Disabled {
        disabled: bool,
    },
}

impl Axis {
    fn validate(&self) -> Result<(), String> {
        match self {
            Self::Relative {
                relative,
                sensitivity,
            } if !matches!(relative, 0 | 1 | 6 | 8)
                || !(-10000.0..=10000.0).contains(sensitivity) =>
            {
                Err("relative axes require code 0, 1, 6 or 8 and sensitivity within ±10000".into())
            }
            Self::Directional {
                negative,
                positive,
                threshold,
                repeat_hz,
            } => {
                if negative.is_none() && positive.is_none() {
                    return Err("a directional axis needs at least one direction".into());
                }
                if !(0.01..=1.0).contains(threshold) || !(0.0..=30.0).contains(repeat_hz) {
                    return Err(
                        "axis threshold must be in [0.01, 1] and repeat_hz in [0, 30]".into(),
                    );
                }
                for binding in [negative, positive].into_iter().flatten() {
                    binding.validate()?;
                }
                Ok(())
            }
            Self::Disabled { disabled: false } => Err("disabled must be true".into()),
            _ => Ok(()),
        }
    }
}

impl Config {
    fn validate(&mut self) -> Result<(), String> {
        if !(0.0..1.0).contains(&self.deadzone) || !(0.1..=8.0).contains(&self.acceleration) {
            return Err("deadzone must be in [0, 1) and acceleration in [0.1, 8]".into());
        }
        if !self.layers.contains_key("desktop") {
            return Err("missing desktop layer".into());
        }
        for (button, layer) in &self.modifiers {
            if !CONTROLS.contains(&button.as_str()) || !self.layers.contains_key(layer) {
                return Err(format!("invalid modifier {button:?} for layer {layer:?}"));
            }
        }
        for (name, layer) in &mut self.layers {
            for (button, binding) in &layer.buttons {
                if !CONTROLS.contains(&button.as_str()) {
                    return Err(format!("unknown button {button:?} in layer {name:?}"));
                }
                binding
                    .validate()
                    .map_err(|why| format!("{name}.{button}: {why}"))?;
            }
            for (axis, binding) in &layer.axes {
                if !AXES.contains(&axis.as_str()) {
                    return Err(format!("unknown axis {axis:?} in layer {name:?}"));
                }
                binding
                    .validate()
                    .map_err(|why| format!("{name}.{axis}: {why}"))?;
            }
            if let Some(combos) = &mut layer.combos {
                let mut seen = BTreeSet::new();
                for combo in combos.iter() {
                    if combo.buttons.len() < 2
                        || !combo
                            .buttons
                            .iter()
                            .all(|button| CONTROLS.contains(&button.as_str()))
                        || !seen.insert(combo.buttons.clone())
                    {
                        return Err(format!(
                            "invalid or duplicate combination in layer {name:?}"
                        ));
                    }
                    combo.binding.validate()?;
                }
                // A longer match consumes its buttons before a shorter overlapping combination.
                combos.sort_by_key(|combo| std::cmp::Reverse(combo.buttons.len()));
            }
        }
        Ok(())
    }
}

#[derive(Default)]
struct AxisState {
    fraction: f64,
    direction: i8,
    next_repeat: f64,
    blocked: bool,
}

impl AxisState {
    fn tick(
        &mut self,
        binding: &Axis,
        value: f64,
        dt: f64,
        config: &Config,
        keys: &mut BTreeSet<u16>,
        events: &mut Vec<Event>,
    ) {
        match binding {
            Axis::Relative {
                relative,
                sensitivity,
            } => {
                let magnitude = ((value.abs() - config.deadzone) / (1.0 - config.deadzone))
                    .max(0.0)
                    .powf(config.acceleration);
                self.fraction += magnitude.copysign(value) * sensitivity * dt;
                let whole = self.fraction.trunc() as i32;
                self.fraction -= f64::from(whole);
                if whole != 0 {
                    events.push(Event::Rel(*relative, whole));
                }
            }
            Axis::Directional {
                negative,
                positive,
                threshold,
                repeat_hz,
            } => {
                let direction = if value.abs() >= *threshold {
                    if value < 0.0 {
                        -1
                    } else {
                        1
                    }
                } else {
                    0
                };
                if direction == 0 {
                    self.blocked = false;
                    self.direction = 0;
                    return;
                }
                if self.blocked {
                    return;
                }
                let first = direction != self.direction;
                self.direction = direction;
                self.next_repeat -= dt;
                let emit = first || (*repeat_hz > 0.0 && self.next_repeat <= 0.0);
                if emit && *repeat_hz > 0.0 {
                    self.next_repeat = repeat_hz.recip();
                }
                if let Some(binding) = if direction < 0 { negative } else { positive } {
                    binding.emit(emit || matches!(binding, Binding::Key { .. }), keys, events);
                }
            }
            Axis::Disabled { .. } => {}
        }
    }
}

pub struct Engine {
    config: Config,
    layer: String,
    previous_buttons: Buttons,
    previous_axes: [f64; 4],
    blocked: Buttons,
    combo_consumed: Buttons,
    active_combos: BTreeSet<usize>,
    pending: BTreeMap<&'static str, f64>,
    pressed_keys: BTreeSet<u16>,
    axes: [AxisState; 4],
}

impl Engine {
    pub fn new(config: Value) -> Result<Self, String> {
        let mut config: Config =
            serde_json::from_value(config).map_err(|error| error.to_string())?;
        config.validate()?;
        Ok(Self {
            config,
            layer: "desktop".into(),
            previous_buttons: Buttons::new(),
            previous_axes: [0.0; 4],
            blocked: Buttons::new(),
            combo_consumed: Buttons::new(),
            active_combos: BTreeSet::new(),
            pending: BTreeMap::new(),
            pressed_keys: BTreeSet::new(),
            axes: Default::default(),
        })
    }

    pub fn layer(&self) -> &str {
        &self.layer
    }

    fn release_keys(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.pressed_keys)
            .into_iter()
            .map(|code| Event::Key(code, false))
            .collect()
    }

    pub fn reset(&mut self) -> Vec<Event> {
        self.layer = "desktop".into();
        self.previous_buttons.clear();
        self.previous_axes = [0.0; 4];
        self.blocked.clear();
        self.combo_consumed.clear();
        self.active_combos.clear();
        self.pending.clear();
        self.axes = Default::default();
        self.release_keys()
    }

    pub fn tick(&mut self, pad: &Pad, dt: f64) -> Vec<Event> {
        let dt = if dt.is_finite() {
            dt.clamp(0.0, 0.1)
        } else {
            0.0
        };
        let buttons: Buttons = pad.buttons.iter().copied().collect();
        let held_layer = self
            .config
            .modifiers
            .iter()
            .rfind(|(button, _)| buttons.contains(button.as_str()))
            .map_or("desktop", |(_, layer)| layer.as_str());

        let mut events = Vec::new();
        let layer_changed = held_layer != self.layer;
        if layer_changed {
            self.layer = held_layer.into();
            events.extend(self.release_keys());
            self.blocked = buttons
                .intersection(&self.previous_buttons)
                .copied()
                .collect();
            self.combo_consumed.clear();
            self.active_combos.clear();
            self.pending.clear();
            self.axes = Default::default();
        }
        self.blocked.retain(|button| buttons.contains(button));
        self.combo_consumed
            .retain(|button| buttons.contains(button));

        let desktop = &self.config.layers["desktop"];
        let layer = &self.config.layers[&self.layer];
        let combos = layer
            .combos
            .as_deref()
            .or(desktop.combos.as_deref())
            .unwrap_or_default();
        let mut keys = BTreeSet::new();
        let mut matched = Buttons::new();
        let mut active_combos = BTreeSet::new();

        for (index, combo) in combos.iter().enumerate() {
            if !combo.buttons.iter().all(|button| {
                buttons.contains(button.as_str())
                    && !matched.contains(button.as_str())
                    && (!self.blocked.contains(button.as_str())
                        || self.config.modifiers.contains_key(button))
            }) {
                continue;
            }

            matched.extend(
                buttons
                    .iter()
                    .copied()
                    .filter(|button| combo.buttons.contains(*button)),
            );
            active_combos.insert(index);
            let fresh = !self.active_combos.contains(&index)
                && combo
                    .buttons
                    .iter()
                    .any(|button| !self.previous_buttons.contains(button.as_str()));
            combo.binding.emit(
                fresh
                    || self.active_combos.contains(&index)
                        && matches!(combo.binding, Binding::Key { .. }),
                &mut keys,
                &mut events,
            );
        }
        self.active_combos = active_combos;
        self.combo_consumed.extend(matched);

        for (&button, _) in self.pending.iter() {
            if !buttons.contains(button) {
                let binding = layer
                    .buttons
                    .get(button)
                    .or_else(|| desktop.buttons.get(button));
                if let Some(binding) = binding {
                    if let Binding::Key { key } = binding {
                        if !self.pressed_keys.contains(key) && !keys.contains(key) {
                            events.extend([Event::Key(*key, true), Event::Key(*key, false)]);
                        }
                    } else {
                        binding.emit(true, &mut keys, &mut events);
                    }
                }
            }
        }
        self.pending
            .retain(|button, _| buttons.contains(button) && !self.combo_consumed.contains(button));

        for button in buttons.iter().copied() {
            if self.config.modifiers.contains_key(button)
                || self.blocked.contains(button)
                || self.combo_consumed.contains(button)
            {
                continue;
            }

            let Some(binding) = layer
                .buttons
                .get(button)
                .or_else(|| desktop.buttons.get(button))
            else {
                continue;
            };
            let mut fresh = !self.previous_buttons.contains(button);
            if fresh && combos.iter().any(|combo| combo.buttons.contains(button)) {
                self.pending.insert(button, COMBO_GRACE);
            }
            if let Some(time_left) = self.pending.get_mut(button) {
                if !fresh {
                    *time_left -= dt;
                }
                if *time_left > 0.0 {
                    continue;
                }
                self.pending.remove(button);
                fresh = true;
            }
            binding.emit(
                fresh || matches!(binding, Binding::Key { .. }),
                &mut keys,
                &mut events,
            );
        }

        for (index, axis) in AXES.iter().enumerate() {
            if let Some(binding) = layer.axes.get(*axis).or_else(|| desktop.axes.get(*axis)) {
                if let Axis::Directional { threshold, .. } = binding {
                    if layer_changed && self.previous_axes[index].abs() >= *threshold {
                        self.axes[index].blocked = true;
                    }
                }
                self.axes[index].tick(
                    binding,
                    pad.axes[index].clamp(-1.0, 1.0),
                    dt,
                    &self.config,
                    &mut keys,
                    &mut events,
                );
            }
        }

        events.extend(
            self.pressed_keys
                .difference(&keys)
                .map(|&code| Event::Key(code, false)),
        );
        events.extend(
            keys.difference(&self.pressed_keys)
                .map(|&code| Event::Key(code, true)),
        );
        self.previous_buttons = buttons;
        self.previous_axes = pad.axes;
        self.pressed_keys = keys;
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> Value {
        serde_json::from_str(include_str!("../default.json")).unwrap()
    }

    fn pad(buttons: &[&'static str]) -> Pad {
        Pad {
            buttons: buttons.to_vec(),
            ..Pad::default()
        }
    }

    fn action(events: &[Event], expected: &str) -> bool {
        events
            .iter()
            .any(|event| matches!(event, Event::Action(value) if value.get(expected).is_some()))
    }

    #[test]
    fn momentary_layers_release_keys_and_preserve_inheritance() {
        let mut engine = Engine::new(config()).unwrap();
        assert!(matches!(
            engine.tick(&pad(&["rt"]), 0.01).as_slice(),
            [Event::Key(272, true)]
        ));
        assert!(matches!(
            engine.tick(&pad(&["y1", "rt"]), 0.01).as_slice(),
            [Event::Key(272, false)]
        ));
        assert_eq!(engine.layer(), "window");
        engine.tick(&pad(&["y1"]), 0.01);
        assert!(matches!(
            engine.tick(&pad(&["y1", "rt"]), 0.01).as_slice(),
            [Event::Key(272, true)]
        ));
        assert!(action(
            &engine.tick(&pad(&["y1", "y2", "up"]), 0.01),
            "FocusWorkspaceUp"
        ));
        assert_eq!(engine.layer(), "workspace");
        engine.tick(&pad(&["y1"]), 0.01);
        assert_eq!(engine.layer(), "window");
        engine.tick(&Pad::default(), 0.01);
        assert_eq!(engine.layer(), "desktop");
    }

    #[test]
    fn stick_deadzone_fraction_and_directional_repeat() {
        let mut engine = Engine::new(config()).unwrap();
        let mut input = Pad {
            axes: [0.0, 0.0, 0.17, 0.0],
            ..Pad::default()
        };
        assert!(engine.tick(&input, 0.1).is_empty());
        input.axes[2] = 1.0;
        assert!(matches!(engine.tick(&input, 0.0005).as_slice(), []));
        assert!(matches!(
            engine.tick(&input, 0.0005).as_slice(),
            [Event::Rel(0, 1)]
        ));

        input.buttons.push("y1");
        assert!(engine.tick(&input, 0.01).is_empty());
        input.axes[2] = 0.0;
        assert!(engine.tick(&input, 0.01).is_empty());
        input.axes[2] = 1.0;
        assert!(action(&engine.tick(&input, 0.01), "SetWindowWidth"));
        assert!(engine.tick(&input, 0.1).is_empty());
        assert!(action(&engine.tick(&input, 0.026), "SetWindowWidth"));
    }

    #[test]
    fn chord_works_without_firing_individual_buttons() {
        let mut options = config();
        options["layers"]["desktop"]["combos"] = json!([
            { "buttons": ["a", "b"], "binding": { "action": "ToggleOverview" } }
        ]);
        let mut engine = Engine::new(options).unwrap();
        assert!(engine.tick(&pad(&["a"]), 0.01).is_empty());
        let events = engine.tick(&pad(&["a", "b"]), 0.01);
        assert_eq!(events.len(), 1);
        assert!(action(&events, "ToggleOverview"));
        assert!(engine.tick(&pad(&["a"]), 0.01).is_empty());
        assert!(engine.tick(&Pad::default(), 0.01).is_empty());
        assert!(engine.tick(&pad(&["a"]), 0.01).is_empty());
        assert!(matches!(
            engine.tick(&Pad::default(), 0.01).as_slice(),
            [Event::Key(28, true), Event::Key(28, false)]
        ));
    }

    #[test]
    fn duplicate_key_bindings_release_only_after_the_last_button() {
        let mut options = config();
        options["layers"]["desktop"]["buttons"]["lt"] = json!({"key": 272});
        let mut engine = Engine::new(options).unwrap();
        assert!(matches!(
            engine.tick(&pad(&["rt", "lt"]), 0.01).as_slice(),
            [Event::Key(272, true)]
        ));
        assert!(engine.tick(&pad(&["rt"]), 0.01).is_empty());
        assert!(matches!(
            engine.reset().as_slice(),
            [Event::Key(272, false)]
        ));
        assert!(engine.reset().is_empty());
    }

    #[test]
    fn validates_invalid_bindings() {
        let mut options = config();
        options["layers"]["desktop"]["axes"]["rx"] = json!({"relative": 99, "sensitivity": 1100});
        assert!(Engine::new(options).is_err());
    }
}
