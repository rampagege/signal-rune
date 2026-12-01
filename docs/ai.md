# AI: unread summaries and voice to text

Both run on this Mac by default, through `sr-ai`: a small Swift helper beside sr
(`helper/sr-ai/main.swift`) for Apple's on-device language model (FoundationModels) and speech
transcriber (SpeechAnalyzer), which only Swift can reach. sr starts it for one job and it exits.
It needs macOS 26 or later; the language model also needs Apple Intelligence turned on.
Settings → AI says whether this Mac can run them.

## Unread summaries

A chat opened with three or more unread messages shows 总结 (summarize) on its "N 条未读消息"
line. The summary appears under the line: one to six points, each with 跳到 (go to) the message
it comes from, and who made it ("may be wrong"). Up to the last 60 unread messages go to the
on-device model (its context is small), up to 300 to a service. A voice message counts by its
words once it has been transcribed.

Who summarizes (Settings → AI → 总结用):

| Choice | Where the messages go | Model (affordable by default) |
|---|---|---|
| 本机 (this Mac) | nowhere | Apple's on-device model |
| Claude | Anthropic | `claude-haiku-5-5` (Messages API, structured output) |
| Grok | xAI | `grok-4.20-0309-non-reasoning` |
| Muse Spark | Meta | `muse-spark-1.1` |
| 其他 (other) | the address you give | any OpenAI-compatible `/chat/completions` |

The model field overrides the default. Keys are kept in the encrypted attachment cache.

## Voice to text

On this Mac, a voice message is transcribed as soon as it has downloaded (about a second),
its words shown under the waveform and kept in the encrypted cache. Its language isn't the app's:
the helper hears it in the first two languages of this Mac's language list and in English, and
keeps whichever the recognizer is surest of (one pass per language). A run of commas for what
it couldn't make out is dropped; nothing but punctuation counts as nothing heard. A voice message in a chat
an agent looks after is downloaded and transcribed when it arrives, so the agent reads it
(`read_messages` gives `voice_text`; a hosting run's prompt has the words).

Through Grok (xAI's `POST /v1/stt`), only a voice message you press 转文字 (transcribe) on is
sent, since every one would go to xAI otherwise.

## Checking a build

`sr --ai-probe <audio file>` transcribes the file and summarizes a few made-up messages with the
on-device models, through the same code, and prints what came back and how long it took.

The diagnostics log records that a job ran, how long, and whether it worked; never the words.
