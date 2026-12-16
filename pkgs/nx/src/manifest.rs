//! The commands, from the JSON home/nx.nix writes: groups of commands,
//! each with its program and the options it takes.

use serde_json::Value;

#[derive(Clone, Debug)]
pub struct Command {
    pub name: String,
    pub group: String,
    pub desc: String,
    pub note: String,
    pub program: String,
    /// asked before it runs
    pub confirm: Option<String>,
    pub fields: Vec<Field>,
}

#[derive(Clone, Debug)]
pub enum Field {
    /// passes `value` when on
    Flag { value: String, desc: String, on: bool },
    /// passes what's typed (split into words with `split`)
    Text {
        label: String,
        placeholder: String,
        required: Required,
        /// shown only for these values of the command's choice
        when: Option<Vec<String>>,
        split: bool,
        value: String,
    },
    /// passes the picked option's value (split into words)
    Choice { label: String, options: Vec<Opt>, sel: usize },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Required {
    No,
    Yes,
    /// for these values of the command's choice
    When(Vec<String>),
}

#[derive(Clone, Debug)]
pub struct Opt {
    pub label: String,
    pub value: String,
    pub desc: String,
    pub confirm: Option<String>,
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn strings(v: Option<&Value>) -> Option<Vec<String>> {
    Some(v?.as_array()?.iter().filter_map(Value::as_str).map(String::from).collect())
}

fn confirm(v: &Value) -> Option<String> {
    v.get("confirm").and_then(Value::as_str).map(String::from)
}

pub fn parse(text: &str) -> Result<Vec<Command>, String> {
    let root: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for g in root.as_array().ok_or("not a list of groups")? {
        let group = s(g, "name");
        for c in g.get("commands").and_then(Value::as_array).into_iter().flatten() {
            let fields = c.get("fields").and_then(Value::as_array).into_iter().flatten().filter_map(field).collect();
            out.push(Command {
                name: s(c, "name"),
                group: group.clone(),
                desc: s(c, "desc"),
                note: s(c, "note"),
                program: s(c, "program"),
                confirm: confirm(c),
                fields,
            });
        }
    }
    Ok(out)
}

fn field(f: &Value) -> Option<Field> {
    Some(match f.get("kind")?.as_str()? {
        "flag" => Field::Flag { value: s(f, "value"), desc: s(f, "desc"), on: false },
        "text" => Field::Text {
            label: s(f, "label"),
            placeholder: s(f, "placeholder"),
            required: match f.get("required") {
                Some(Value::Bool(true)) => Required::Yes,
                Some(v @ Value::Array(_)) => Required::When(strings(Some(v)).unwrap_or_default()),
                _ => Required::No,
            },
            when: strings(f.get("when")),
            split: f.get("split").and_then(Value::as_bool).unwrap_or(false),
            value: String::new(),
        },
        "choice" => Field::Choice {
            label: s(f, "label"),
            options: f
                .get("options")?
                .as_array()?
                .iter()
                .map(|o| Opt { label: s(o, "label"), value: s(o, "value"), desc: s(o, "desc"), confirm: confirm(o) })
                .collect(),
            sel: 0,
        },
        _ => return None,
    })
}

/// how a field stands with the others filled in as they are
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Shown,
    /// not for the picked choice
    Hidden,
    /// an earlier text is empty, so this one can't be passed
    Blocked,
}

impl Command {
    /// the value of the command's choice, if it has one
    pub fn choice(&self) -> Option<&Opt> {
        self.fields.iter().find_map(|f| match f {
            Field::Choice { options, sel, .. } => options.get(*sel),
            _ => None,
        })
    }

    pub fn states(&self) -> Vec<State> {
        let picked = self.choice().map(|o| o.value.as_str());
        let mut empty_before = None;
        self.fields
            .iter()
            .map(|f| match f {
                Field::Text { when, value, label, .. } => {
                    if when.as_ref().is_some_and(|w| !w.iter().any(|v| Some(v.as_str()) == picked)) {
                        return State::Hidden;
                    }
                    let st = if empty_before.is_some() { State::Blocked } else { State::Shown };
                    if value.trim().is_empty() && empty_before.is_none() {
                        empty_before = Some(label.clone());
                    }
                    st
                }
                _ => State::Shown,
            })
            .collect()
    }

    /// the label of the first empty text before field `i`
    pub fn blocked_by(&self, i: usize) -> Option<String> {
        let st = self.states();
        self.fields[..i].iter().zip(&st).find_map(|(f, s)| match f {
            Field::Text { value, label, .. } if *s == State::Shown && value.trim().is_empty() => Some(label.clone()),
            _ => None,
        })
    }

    /// the fields that need a value and don't have one
    pub fn missing(&self) -> Option<usize> {
        let picked = self.choice().map(|o| o.value.clone()).unwrap_or_default();
        let st = self.states();
        self.fields.iter().enumerate().find_map(|(i, f)| match f {
            Field::Text { required, value, .. } if st[i] != State::Hidden && value.trim().is_empty() => {
                let need = match required {
                    Required::No => false,
                    Required::Yes => true,
                    Required::When(w) => w.contains(&picked),
                };
                need.then_some(i)
            }
            _ => None,
        })
    }

    pub fn needs(&self, i: usize) -> bool {
        let picked = self.choice().map(|o| o.value.clone()).unwrap_or_default();
        match &self.fields[i] {
            Field::Text { required: Required::Yes, .. } => true,
            Field::Text { required: Required::When(w), .. } => w.contains(&picked),
            _ => false,
        }
    }

    /// the arguments the options make
    pub fn args(&self) -> Vec<String> {
        let st = self.states();
        let mut out = Vec::new();
        for (f, s) in self.fields.iter().zip(st) {
            if s != State::Shown {
                continue;
            }
            match f {
                Field::Flag { value, on: true, .. } => out.push(value.clone()),
                Field::Flag { .. } => {}
                Field::Choice { options, sel, .. } => {
                    if let Some(o) = options.get(*sel) {
                        out.extend(o.value.split_whitespace().map(String::from));
                    }
                }
                Field::Text { value, split, .. } => {
                    if *split {
                        out.extend(value.split_whitespace().map(home));
                    } else if !value.trim().is_empty() {
                        out.push(home(value.trim()));
                    }
                }
            }
        }
        out
    }

    /// what it asks before running, with the options as they are
    pub fn asks(&self) -> Option<String> {
        self.choice().and_then(|o| o.confirm.clone()).or_else(|| self.confirm.clone())
    }

    /// `nx push --no-check 'a message'`
    pub fn line(&self) -> String {
        let mut l = format!("nx {}", self.name);
        for a in self.args() {
            l.push(' ');
            l.push_str(&quote(&a));
        }
        l
    }
}

/// ~/ as the shell would read it, since nothing runs through one
fn home(s: &str) -> String {
    match (s.strip_prefix('~'), std::env::var("HOME")) {
        (Some(rest), Ok(h)) if rest.is_empty() || rest.starts_with('/') => format!("{h}{rest}"),
        _ => s.to_string(),
    }
}

/// a word as the shell would need it typed
pub fn quote(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "_./:=@%+,-".contains(c)) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const SAMPLE: &str = r#"[
      {"name": "daily", "commands": [
        {"name": "rebuild", "desc": "Rebuild and switch", "note": "shows what changed", "program": "/bin/nxrebuild"},
        {"name": "push", "desc": "Check every host, commit and push", "program": "/bin/nxpush",
         "fields": [
           {"kind": "flag", "value": "--no-check", "desc": "skip checking every host first"},
           {"kind": "text", "label": "message", "placeholder": "update"}]}]},
      {"name": "upkeep", "commands": [
        {"name": "clean", "desc": "Remove old generations, keep 3", "program": "/bin/nxclean",
         "confirm": "remove all but the last 3 generations?"}]},
      {"name": "setup", "commands": [
        {"name": "host", "desc": "Make a generic machine a host of its own", "program": "/bin/nxnewhost",
         "fields": [
           {"kind": "choice", "label": "do", "options": [
             {"label": "show", "value": "--dry", "desc": "only print"},
             {"label": "make", "value": "", "desc": "write it", "confirm": "make this machine its own host?"},
             {"label": "import", "value": "--import", "desc": "add a packed host"}]},
           {"kind": "text", "label": "name", "when": ["--dry", ""], "required": [""]},
           {"kind": "text", "label": "file", "when": ["--import"], "required": ["--import"]}]},
        {"name": "autostart", "desc": "Apps started at login", "program": "/bin/nxautostart",
         "fields": [
           {"kind": "choice", "label": "do", "options": [
             {"label": "list", "value": "", "desc": "what starts"},
             {"label": "add", "value": "add", "desc": "start an app"}]},
           {"kind": "text", "label": "app", "when": ["add"], "placeholder": "pick in fuzzel"},
           {"kind": "text", "label": "seconds", "when": ["add"]}]},
        {"name": "secrets", "desc": "The weather key and birthdays", "program": "/bin/nxsecrets",
         "fields": [
           {"kind": "choice", "label": "do", "options": [
             {"label": "unpack", "value": "unpack", "desc": "put them in place"},
             {"label": "replace", "value": "unpack --replace", "desc": "over yours"}]}]},
        {"name": "port", "desc": "Open or close a firewall port", "program": "/bin/nxport",
         "fields": [
           {"kind": "text", "label": "port", "required": true, "placeholder": "8080"},
           {"kind": "flag", "value": "close", "desc": "close it instead"}]}]},
      {"name": "tools", "commands": [
        {"name": "run", "desc": "Run a package without installing it", "program": "/bin/nxrun",
         "fields": [{"kind": "text", "label": "package", "required": true, "split": true}]}]}
    ]"#;

    pub fn sample() -> Vec<Command> {
        parse(SAMPLE).unwrap()
    }

    fn get(cs: &mut [Command], name: &str) -> Command {
        cs.iter().find(|c| c.name == name).unwrap().clone()
    }

    fn set_text(c: &mut Command, i: usize, v: &str) {
        if let Field::Text { value, .. } = &mut c.fields[i] {
            *value = v.into();
        }
    }

    fn pick(c: &mut Command, n: usize) {
        if let Field::Choice { sel, .. } = &mut c.fields[0] {
            *sel = n;
        }
    }

    #[test]
    fn reads_groups_and_fields() {
        let cs = sample();
        assert_eq!(cs.len(), 8);
        assert_eq!(cs[1].group, "daily");
        assert_eq!(cs[2].confirm.as_deref(), Some("remove all but the last 3 generations?"));
        assert!(matches!(&cs[3].fields[1], Field::Text { required: Required::When(w), .. } if w == &[""]));
        assert!(matches!(&cs[5].fields[0], Field::Choice { options, .. } if options.len() == 2));
        assert!(parse("{}").is_err());
        assert!(parse("nope").is_err());
    }

    #[test]
    fn flags_and_text_make_args() {
        let mut cs = sample();
        let mut push = get(&mut cs, "push");
        assert!(push.args().is_empty());
        if let Field::Flag { on, .. } = &mut push.fields[0] {
            *on = true;
        }
        set_text(&mut push, 1, "fix the bar");
        assert_eq!(push.args(), ["--no-check", "fix the bar"]);
        assert_eq!(push.line(), "nx push --no-check 'fix the bar'");
        let mut run = get(&mut cs, "run");
        set_text(&mut run, 0, " hello  --version ");
        assert_eq!(run.args(), ["hello", "--version"]);
    }

    #[test]
    fn choices_show_their_fields() {
        let mut cs = sample();
        let mut host = get(&mut cs, "host");
        assert_eq!(host.states(), [State::Shown, State::Shown, State::Hidden]);
        assert_eq!(host.args(), ["--dry"]);
        assert_eq!(host.missing(), None);
        assert_eq!(host.asks(), None);
        pick(&mut host, 1);
        assert_eq!(host.missing(), Some(1));
        assert_eq!(host.asks().as_deref(), Some("make this machine its own host?"));
        set_text(&mut host, 1, "x1");
        assert_eq!(host.args(), ["x1"]);
        pick(&mut host, 2);
        assert_eq!(host.states(), [State::Shown, State::Hidden, State::Shown]);
        assert_eq!(host.missing(), Some(2));
        set_text(&mut host, 2, "~/x.tar.gz");
        let h = std::env::var("HOME").unwrap();
        assert_eq!(host.args(), ["--import".to_string(), format!("{h}/x.tar.gz")]);
        set_text(&mut host, 2, "/tmp/a b.tar.gz");
        assert_eq!(host.args(), ["--import", "/tmp/a b.tar.gz"]);
        assert_eq!(host.line(), "nx host --import '/tmp/a b.tar.gz'");
        let mut secrets = get(&mut cs, "secrets");
        pick(&mut secrets, 1);
        assert_eq!(secrets.args(), ["unpack", "--replace"]);
    }

    #[test]
    fn a_later_text_waits_for_an_earlier_one() {
        let mut cs = sample();
        let mut a = get(&mut cs, "autostart");
        pick(&mut a, 1);
        set_text(&mut a, 2, "10");
        assert_eq!(a.states(), [State::Shown, State::Shown, State::Blocked]);
        assert_eq!(a.blocked_by(2).as_deref(), Some("app"));
        assert_eq!(a.args(), ["add"]);
        set_text(&mut a, 1, "kitty");
        assert_eq!(a.args(), ["add", "kitty", "10"]);
        // flags after an empty text still go
        let mut port = get(&mut cs, "port");
        assert_eq!(port.missing(), Some(0));
        set_text(&mut port, 0, "8080");
        if let Field::Flag { on, .. } = &mut port.fields[1] {
            *on = true;
        }
        assert_eq!(port.args(), ["8080", "close"]);
    }

    #[test]
    fn quotes_like_the_shell() {
        assert_eq!(quote("--dry"), "--dry");
        assert_eq!(quote(""), "''");
        assert_eq!(quote("it's"), r"'it'\''s'");
        assert_eq!(quote("a b"), "'a b'");
    }
}
