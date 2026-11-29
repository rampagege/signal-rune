//! Deterministic fictional conversations: mixed Chinese, English and emoji, varied lengths.

pub struct Conv {
    pub id: String,
    pub name: String,
    pub unread: u32,
    pub messages: Vec<Msg>,
}

pub struct Msg {
    pub id: String,
    pub mine: bool,
    pub body: String,
    pub time: String,
}

const NAMES: &[&str] = &[
    "Alice 王", "产品群", "Bob", "家人 👨‍👩‍👧", "李雷", "韩梅梅", "Design crit", "周末徒步",
    "Carol", "后端组", "Dave", "读书会 📚", "Eve", "张三", "Frank", "猫咪照片群 🐱",
];

const SENTENCES: &[&str] = &[
    "好的，收到。",
    "今天下午三点开会，别忘了带上周的数据。",
    "Sounds good, let's ship it.",
    "我觉得这个方案可以再简化一点，先把核心流程跑通，边角的情况后面再补。",
    "Can you send me the latest build?",
    "哈哈哈哈 😂",
    "周末去爬山吗？天气预报说是晴天 ☀️",
    "The QR code expired, I'll generate a new one.",
    "刚看了下日志，问题出在重连那块，websocket 断开后没有正确重放未确认的消息。",
    "👍",
    "Let me check and get back to you in a bit.",
    "晚饭吃什么？火锅还是烤肉 🍲",
    "这个 bug 复现步骤：1. 断网 2. 发三条消息 3. 恢复网络。第二条会丢。",
    "OK!",
    "我们下周把 Rune 的 spike 结果过一遍，看看要不要正式立项。",
    "Mixed text: Rune 渲染 CJK 和 emoji 🎉 in one line, plus a long URL https://example.com/a/very/long/path/that/should/wrap/somewhere",
];

/// Tiny LCG so fixtures are identical on every run and machine.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

pub fn conversations(long_len: usize) -> Vec<Conv> {
    let mut rng = Rng(0x5157_4e41_4c52_554e);
    NAMES
        .iter()
        .enumerate()
        .map(|(c, name)| {
            let len = if c == 0 { long_len } else { 20 + rng.below(180) };
            let messages = (0..len).map(|i| message(&mut rng, c, i, len)).collect();
            Conv { id: format!("c{c}"), name: (*name).into(), unread: (rng.below(5) as u32).saturating_sub(2), messages }
        })
        .collect()
}

fn message(rng: &mut Rng, c: usize, i: usize, len: usize) -> Msg {
    let parts = 1 + rng.below(3);
    let body = (0..parts).map(|_| SENTENCES[rng.below(SENTENCES.len())]).collect::<Vec<_>>().join(" ");
    let minutes = 9 * 60 + (i * 720 / len.max(1));
    Msg {
        id: format!("c{c}-m{i}"),
        mine: rng.below(3) == 0,
        body,
        time: format!("{:02}:{:02}", minutes / 60 % 24, minutes % 60),
    }
}
