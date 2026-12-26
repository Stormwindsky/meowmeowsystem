//! Translates Scratch blocks into C state machines (one function per script).
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

pub struct Compiler<'a> {
    pub targets: &'a [&'a Value], // [0] is the stage, sprite i is targets[i + 1]
    pub vars: Vec<String>,
    pub skipped: BTreeSet<String>,
    pub sounds: HashMap<(usize, String), (u8, u8, u32)>, // address, length, frames
    me: usize, script: usize, state: usize, loops: usize, depth: usize,
    labels: Vec<usize>,
    args: HashMap<String, String>,
    hats: Vec<(String, String)>,
}

fn num(s: &str) -> i32 { s.parse::<f64>().map_or(0, |f| f.round().clamp(-32000.0, 32000.0) as i32) }

impl<'a> Compiler<'a> {
    pub fn new(targets: &'a [&'a Value]) -> Self {
        Compiler { targets, vars: vec![], skipped: BTreeSet::new(), sounds: HashMap::new(), me: 0, script: 0, state: 0, loops: 0, depth: 0, labels: vec![], args: HashMap::new(), hats: vec![] }
    }
    pub fn var(&mut self, id: &str) -> usize {
        self.vars.iter().position(|v| v == id).unwrap_or_else(|| { self.vars.push(id.into()); self.vars.len() - 1 })
    }
    fn block(&self, id: &str) -> &'a Value { &self.targets[self.me]["blocks"][id] }
    fn sprite(&self, name: &str) -> Option<usize> { self.targets.iter().skip(1).position(|t| t["name"] == name) }

    fn input(&mut self, b: &Value, name: &str) -> String {
        let v = &b["inputs"][name][1];
        if let Some(id) = v.as_str() { let r = self.block(id); return self.expr(r); }
        match v[0].as_i64() {
            Some(12) => format!("var[{}]", self.var(v[2].as_str().unwrap_or(""))),
            _ => num(&v[1].as_str().map(String::from).unwrap_or_else(|| v[1].to_string())).to_string(),
        }
    }
    /// The text chosen in a dropdown menu (or typed in a text slot).
    fn menu(&self, b: &Value, name: &str) -> String {
        let v = &b["inputs"][name][1];
        match v.as_str() {
            Some(id) => self.block(id)["fields"].as_object().and_then(|f| f.values().next()).and_then(|f| f[0].as_str()).unwrap_or("").into(),
            None => v[1].as_str().unwrap_or("").into(),
        }
    }
    fn key(&mut self, k: &str) -> u8 {
        match k {
            "space" => 128, "z" | "x" => 64, "enter" => 16, "up arrow" | "w" => 8, "down arrow" | "s" => 4,
            "left arrow" | "a" => 2, "right arrow" | "d" => 1, "any" => 255,
            _ => { self.skipped.insert(format!("key {k}")); 0 }
        }
    }
    fn expr(&mut self, b: &Value) -> String {
        let me = self.me.wrapping_sub(1);
        let op = b["opcode"].as_str().unwrap_or("");
        let two = |c: &mut Self, x: &str, o: &str, y: &str| format!("({} {o} {})", c.input(b, x), c.input(b, y));
        match op {
            "operator_add" => two(self, "NUM1", "+", "NUM2"), "operator_subtract" => two(self, "NUM1", "-", "NUM2"),
            "operator_multiply" => two(self, "NUM1", "*", "NUM2"), "operator_divide" => format!("dv({}, {})", self.input(b, "NUM1"), self.input(b, "NUM2")),
            "operator_mod" => format!("md({}, {})", self.input(b, "NUM1"), self.input(b, "NUM2")),
            "operator_equals" => two(self, "OPERAND1", "==", "OPERAND2"), "operator_gt" => two(self, "OPERAND1", ">", "OPERAND2"),
            "operator_lt" => two(self, "OPERAND1", "<", "OPERAND2"), "operator_and" => two(self, "OPERAND1", "&&", "OPERAND2"),
            "operator_or" => two(self, "OPERAND1", "||", "OPERAND2"),
            "operator_not" => format!("(!{})", self.input(b, "OPERAND")),
            "operator_round" => self.input(b, "NUM"),
            "operator_random" => format!("rnd({}, {})", self.input(b, "FROM"), self.input(b, "TO")),
            "motion_xposition" => format!("sprite[{me}].x"), "motion_yposition" => format!("sprite[{me}].y"),
            "looks_costumenumbername" => format!("(sprite[{me}].costume + 1)"),
            "argument_reporter_string_number" | "argument_reporter_boolean" =>
                self.args.get(b["fields"]["VALUE"][0].as_str().unwrap_or("")).cloned().unwrap_or("0".into()),
            "sensing_keypressed" => { let k = self.menu(b, "KEY_OPTION"); format!("((pad & {}) != 0)", self.key(&k)) }
            "sensing_touchingobject" => {
                let n = self.menu(b, "TOUCHINGOBJECTMENU");
                if n == "_edge_" { return format!("(abs(sprite[{me}].x) > 225 || abs(sprite[{me}].y) > 165)"); }
                self.sprite(&n).map_or("0".into(), |o| format!("touching({me}, {o})"))
            }
            _ => { self.skipped.insert(op.into()); "0".into() }
        }
    }
    fn pause(&mut self, c: &mut String) {
        self.state += 1;
        self.labels.push(self.state);
        let (s, n) = (self.script, self.state);
        c.push_str(&format!("pc[{s}] = {n}; return; L{n}: ;\n"));
    }
    fn counter(&mut self) -> String { self.loops += 1; format!("count[{}]", self.loops - 1) }

    fn chain(&mut self, mut next: Option<&'a str>, c: &mut String) {
        while let Some(id) = next {
            let b = self.block(id);
            self.statement(b, c);
            next = b["next"].as_str();
        }
    }
    fn statement(&mut self, b: &'a Value, c: &mut String) {
        let op = b["opcode"].as_str().unwrap_or("");
        let me = self.me.wrapping_sub(1);
        let sub = |n: &str| b["inputs"][n][1].as_str();
        let field = |n: &str| b["fields"][n][0].as_str().unwrap_or("");
        if op == "looks_switchbackdropto" || op == "looks_nextbackdrop" {
            let list = self.targets[0]["costumes"].as_array().map_or(&[][..], |a| a);
            let n = list.len().clamp(1, 6);
            if op == "looks_nextbackdrop" { c.push_str(&format!("backdrop = (backdrop + 1) % {n};\n")); }
            else if let Some(k) = list.iter().position(|x| x["name"] == self.menu(b, "BACKDROP").as_str()) { c.push_str(&format!("backdrop = {};\n", k.min(n - 1))); }
            else { self.skipped.insert("backdrop by number or name".into()); }
            return;
        }
        if me == usize::MAX && (op.starts_with("motion") || op.starts_with("looks")) { self.skipped.insert(format!("stage {op}")); return; }
        let s = format!("sprite[{me}]");
        match op {
            "control_forever" | "control_repeat" | "control_repeat_until" | "control_wait_until" => {
                self.state += 1;
                let top = self.state;
                self.state += 1;
                let end = self.state;
                let count = if op == "control_repeat" { let n = self.input(b, "TIMES"); let k = self.counter(); c.push_str(&format!("{k} = {n};\n")); Some(k) } else { None };
                c.push_str(&format!("L{top}: ;\n"));
                if let Some(k) = count { c.push_str(&format!("if ({k}-- <= 0) goto L{end};\n")); }
                if op == "control_repeat_until" || op == "control_wait_until" { let e = self.input(b, "CONDITION"); c.push_str(&format!("if ({e}) goto L{end};\n")); }
                self.chain(sub("SUBSTACK"), c);
                self.pause(c);
                c.push_str(&format!("goto L{top};\nL{end}: ;\n"));
            }
            "control_if" | "control_if_else" => {
                let e = self.input(b, "CONDITION");
                c.push_str(&format!("if ({e}) {{\n"));
                self.chain(sub("SUBSTACK"), c);
                if op == "control_if_else" { c.push_str("} else {\n"); self.chain(sub("SUBSTACK2"), c); }
                c.push_str("}\n");
            }
            "control_wait" | "motion_glidesecstoxy" => {
                let raw = &b["inputs"][if op == "control_wait" { "DURATION" } else { "SECS" }][1];
                let frames = raw[1].as_str().and_then(|v| v.parse::<f64>().ok()).or(raw[1].as_f64()).map_or(30, |v| (v * 30.0).round().clamp(1.0, 30000.0) as i32);
                let k = self.counter();
                c.push_str(&format!("{k} = {frames};\n"));
                self.state += 1;
                let top = self.state;
                c.push_str(&format!("L{top}: ;\n"));
                if op != "control_wait" {
                    let (x, y) = (self.input(b, "X"), self.input(b, "Y"));
                    c.push_str(&format!("{s}.x += ({x} - {s}.x) / {k}; {s}.y += ({y} - {s}.y) / {k};\n"));
                }
                self.pause(c);
                c.push_str(&format!("if (--{k} > 0) goto L{top};\n"));
            }
            "control_stop" => match field("STOP_OPTION") {
                "all" => c.push_str("for (i = 0; i < SCRIPTS; ++i) run[i] = 0; return;\n"),
                "this script" => c.push_str(&format!("run[{}] = 0; return;\n", self.script)),
                other => { self.skipped.insert(other.into()); }
            },
            "event_broadcast" | "event_broadcastandwait" => {
                let m = self.menu(b, "BROADCAST_INPUT").to_lowercase();
                let found: Vec<usize> = self.hats.iter().enumerate().filter(|(_, h)| h.0 == "event_whenbroadcastreceived" && h.1 == m).map(|h| h.0).collect();
                for i in &found { c.push_str(&format!("run[{i}] = 1; pc[{i}] = 0;\n")); }
                if op.ends_with("wait") { for i in found { self.pause(c); c.push_str(&format!("if (run[{i}]) return;\n")); } }
            }
            "procedures_call" => {
                let code = &b["mutation"]["proccode"];
                let blocks = self.targets[self.me]["blocks"].as_object();
                let def = blocks.into_iter().flat_map(|m| m.values()).find(|d| d["opcode"] == "procedures_definition"
                    && self.block(d["inputs"]["custom_block"][1].as_str().unwrap_or(""))["mutation"]["proccode"] == *code);
                let Some(def) = def else { return };
                if self.depth > 2 { self.skipped.insert("recursive custom block".into()); return; }
                let m = &self.block(def["inputs"]["custom_block"][1].as_str().unwrap_or(""))["mutation"];
                let list = |k: &str| serde_json::from_str::<Vec<String>>(m[k].as_str().unwrap_or("[]")).unwrap_or_default();
                let args = list("argumentnames").into_iter().zip(list("argumentids")).map(|(n, i)| (n, self.input(b, &i))).collect();
                let old = std::mem::replace(&mut self.args, args);
                self.depth += 1;
                self.chain(def["next"].as_str(), c);
                self.depth -= 1;
                self.args = old;
            }
            "data_setvariableto" | "data_changevariableby" => {
                let v = self.var(b["fields"]["VARIABLE"][1].as_str().unwrap_or(""));
                let x = self.input(b, "VALUE");
                c.push_str(&format!("var[{v}] {} {x};\n", if op.ends_with("to") { "=" } else { "+=" }));
            }
            "motion_gotoxy" => { let (x, y) = (self.input(b, "X"), self.input(b, "Y")); c.push_str(&format!("{s}.x = {x}; {s}.y = {y};\n")); }
            "motion_setx" => { let x = self.input(b, "X"); c.push_str(&format!("{s}.x = {x};\n")); }
            "motion_sety" => { let y = self.input(b, "Y"); c.push_str(&format!("{s}.y = {y};\n")); }
            // Scratch keeps sprites near the stage, so clamp the position
            "motion_changexby" => { let d = self.input(b, "DX"); c.push_str(&format!("move_x({me}, {d});\n")); }
            "motion_changeyby" => { let d = self.input(b, "DY"); c.push_str(&format!("move_y({me}, {d});\n")); }
            "motion_goto" => match self.menu(b, "TO").as_str() {
                "_random_" => c.push_str(&format!("{s}.x = rnd(-220, 220); {s}.y = rnd(-160, 160);\n")),
                n => match self.sprite(n) { Some(o) => c.push_str(&format!("{s}.x = sprite[{o}].x; {s}.y = sprite[{o}].y;\n")), None => { self.skipped.insert(format!("go to {n}")); } },
            },
            "motion_pointindirection" => { let d = self.input(b, "DIRECTION"); c.push_str(&format!("{s}.dir = {d};\n")); }
            "motion_turnright" => { let d = self.input(b, "DEGREES"); c.push_str(&format!("{s}.dir = ({s}.dir + {d}) % 360;\n")); }
            "motion_turnleft" => { let d = self.input(b, "DEGREES"); c.push_str(&format!("{s}.dir = ({s}.dir - {d}) % 360;\n")); }
            "motion_movesteps" => { let d = self.input(b, "STEPS"); c.push_str(&format!("{s}.x += {d} * sin64({s}.dir) / 64; {s}.y += {d} * sin64(90 - {s}.dir) / 64;\n")); }
            "sound_setvolumeto" | "sound_changevolumeby" => {}
            "sound_stopallsounds" => c.push_str("APU.status = 0x0F;\n"),
            "looks_show" => c.push_str(&format!("{s}.visible = 1;\n")),
            "looks_hide" => c.push_str(&format!("{s}.visible = 0;\n")),
            "looks_nextcostume" | "looks_switchcostumeto" => {
                let list = self.targets[self.me]["costumes"].as_array().map_or(&[][..], |a| a);
                let n = list.len().max(1);
                if op == "looks_nextcostume" { c.push_str(&format!("{s}.costume = ({s}.costume + 1) % {n};\n")); }
                else if let Some(k) = list.iter().position(|x| x["name"] == self.menu(b, "COSTUME").as_str()) { c.push_str(&format!("{s}.costume = {k};\n")); }
                else { let e = self.input(b, "COSTUME"); c.push_str(&format!("{s}.costume = ({e} + {}) % {n};\n", n - 1)); }
            }
            "sound_play" | "sound_playuntildone" => {
                // a variable or number dropped in the menu picks a sound by its position
                let value = &b["inputs"]["SOUND_MENU"][1];
                if value.is_array() || value.as_str().is_some_and(|id| self.block(id)["opcode"] != "sound_sounds_menu") {
                    let list = self.targets[self.me]["sounds"].as_array().map_or(&[][..], |a| a);
                    let index = self.input(b, "SOUND_MENU");
                    c.push_str(&format!("switch (md({index} - 1, {})) {{\n", list.len().max(1)));
                    for (k, snd) in list.iter().enumerate() {
                        if let Some(&(address, length, _)) = self.sounds.get(&(self.me, snd["name"].as_str().unwrap_or("").to_string())) {
                            c.push_str(&format!("case {k}: play({address}, {length}); break;\n"));
                        }
                    }
                    c.push_str("}\n");
                    return;
                }
                let name = self.menu(b, "SOUND_MENU");
                if let Some(&(address, length, frames)) = self.sounds.get(&(self.me, name)) {
                    c.push_str(&format!("play({address}, {length});\n"));
                    if op == "sound_playuntildone" {
                        let k = self.counter();
                        self.state += 1;
                        let top = self.state;
                        c.push_str(&format!("{k} = {frames};\nL{top}: ;\n"));
                        self.pause(c);
                        c.push_str(&format!("if (--{k} > 0) goto L{top};\n"));
                    }
                }
            }
            _ => { self.skipped.insert(op.into()); }
        }
    }

    /// Returns the C code of all scripts, including the `scripts` dispatcher.
    pub fn scripts(&mut self) -> String {
        let mut list = vec![];
        for (t, target) in self.targets.iter().enumerate() {
            for (_, b) in target["blocks"].as_object().into_iter().flatten() {
                let op = b["opcode"].as_str().unwrap_or("");
                if !matches!(op, "event_whenflagclicked" | "event_whenkeypressed" | "event_whenbroadcastreceived") { continue; }
                let arg = b["fields"].as_object().and_then(|f| f.values().next()).and_then(|v| v[0].as_str()).unwrap_or("").to_lowercase();
                self.hats.push((op.into(), arg));
                list.push((t, b["next"].as_str()));
            }
        }
        let (mut code, mut start, mut call) = (String::new(), String::new(), String::new());
        for (i, (t, first)) in list.iter().enumerate() {
            (self.me, self.script, self.state) = (*t, i, 0);
            self.labels.clear();
            let mut body = String::new();
            self.chain(*first, &mut body);
            let jumps: String = self.labels.iter().map(|n| format!("case {n}: goto L{n};\n")).collect();
            code.push_str(&format!("static void s{i}(void) {{\nunsigned char i = 0;\nswitch (pc[{i}]) {{\ncase 255: i = 0; break;\n{jumps}}}\n{body}run[{i}] = 0;\n}}\n"));
            let (op, arg) = self.hats[i].clone();
            if op == "event_whenflagclicked" { start.push_str(&format!("run[{i}] = 1;\n")); }
            if op == "event_whenkeypressed" { let k = self.key(&arg); call.push_str(&format!("if ((pad & ~old_pad & {k}) && !run[{i}]) {{ run[{i}] = 1; pc[{i}] = 0; }}\n")); }
            call.push_str(&format!("if (run[{i}]) s{i}();\n"));
        }
        let n = list.len().max(1);
        format!("#define SCRIPTS {n}\nstatic unsigned char run[{n}], pc[{n}];\nstatic int count[{}];\n{code}static void start(void) {{\n{start}}}\nstatic void scripts(void) {{\n{call}}}\n", self.loops.max(1))
    }
}
