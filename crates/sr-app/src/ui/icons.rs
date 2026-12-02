//! The app's own line icons (24-point grid, drawn for this app; tinted with `.color()`).

use rune::Icon;

macro_rules! icon {
    ($name:ident, $id:literal, $body:literal) => {
        pub static $name: Icon = Icon { name: $id, view: 24.0, body: $body };
    };
}

icon!(CHATS, "sr-chats", r#"<path fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" d="M12 4.5c4.6 0 8 2.9 8 6.6s-3.4 6.6-8 6.6c-.9 0-1.8-.1-2.6-.3L5.5 19.5l1-3.4C5 14.9 4 13.1 4 11.1 4 7.4 7.4 4.5 12 4.5Z"/>"#);
icon!(SETTINGS, "sr-settings", r#"<path fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2" fill="none" stroke="currentColor" stroke-width="1.7"/><circle cx="9" cy="17" r="2" fill="none" stroke="currentColor" stroke-width="1.7"/>"#);
icon!(COMPOSE, "sr-compose", r#"<path fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" d="M5 19h3.5L19 8.5 15.5 5 5 15.5V19Z"/><path fill="none" stroke="currentColor" stroke-width="1.7" d="M13.5 7l3.5 3.5"/>"#);
icon!(NOTE, "sr-note", r#"<rect x="6" y="4" width="12" height="16" rx="2.5" fill="none" stroke="currentColor" stroke-width="1.7"/><path fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" d="M9 9h6M9 12.5h6M9 16h3.5"/>"#);
icon!(SEND, "sr-send", r#"<path fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" d="M12 18.5V6M6.5 11.5 12 6l5.5 5.5"/>"#);
icon!(ALERT, "sr-alert", r#"<circle cx="12" cy="12" r="9" fill="currentColor"/><path fill="none" stroke="white" stroke-width="2" stroke-linecap="round" d="M12 7.5v5.5M12 16.5v.1"/>"#);
// A chain link broken apart: this Mac isn't linked any more.
icon!(LINK, "sr-link", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M10.6 7.4 12.2 5.8a3.6 3.6 0 0 1 5.1 5.1l-1.6 1.6"/><path d="M13.4 16.6l-1.6 1.6a3.6 3.6 0 0 1-5.1-5.1l1.6-1.6"/><path d="M9.5 14.5l5-5"/></g>"#);
// A circle with a bar: take away (Signal's "minus-circle").
icon!(MINUS_CIRCLE, "sr-minus-circle", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"><circle cx="12" cy="12" r="8.5"/><path d="M8 12h8"/></g>"#);
icon!(UNLINK, "sr-unlink", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M10.6 7.4 12.2 5.8a3.6 3.6 0 0 1 5.1 5.1l-1.6 1.6"/><path d="M13.4 16.6l-1.6 1.6a3.6 3.6 0 0 1-5.1-5.1l1.6-1.6"/><path d="M5 5l2 2M17 17l2 2M8.5 3.5v2M3.5 8.5h2M15.5 20.5v-2M20.5 15.5h-2"/></g>"#);
// Waves with a stroke through: no connection.
icon!(OFFLINE, "sr-offline", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"><path d="M4.2 9.6a11.2 11.2 0 0 1 15.6 0M7.2 12.9a6.8 6.8 0 0 1 9.6 0M10.3 16.1a2.4 2.4 0 0 1 3.4 0"/><path d="M4.5 4.5l15 15"/></g>"#);
icon!(SMILE, "sr-smile", r#"<circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="1.7"/><path fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" d="M8.5 14c.9 1.3 2.1 2 3.5 2s2.6-.7 3.5-2M9.3 9.6v.6M14.7 9.6v.6"/>"#);
icon!(PLUS, "sr-plus", r#"<path fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" d="M12 5.5v13M5.5 12h13"/>"#);
icon!(PLAY, "sr-play", r#"<path fill="currentColor" d="M8 5.5v13a1 1 0 0 0 1.5.86l10.5-6.5a1 1 0 0 0 0-1.72L9.5 4.64A1 1 0 0 0 8 5.5Z"/>"#);
icon!(PAUSE, "sr-pause", r#"<rect x="6.5" y="5" width="4" height="14" rx="1.2" fill="currentColor"/><rect x="13.5" y="5" width="4" height="14" rx="1.2" fill="currentColor"/>"#);
// Signal's "official chat" badge: a scalloped seal with a tick.
icon!(OFFICIAL, "sr-official", r#"<path fill="currentColor" d="M9.75 3.60Q12.00 0.60 14.25 3.60Q17.70 2.13 18.15 5.85Q21.87 6.30 20.40 9.75Q23.40 12.00 20.40 14.25Q21.87 17.70 18.15 18.15Q17.70 21.87 14.25 20.40Q12.00 23.40 9.75 20.40Q6.30 21.87 5.85 18.15Q2.13 17.70 3.60 14.25Q0.60 12.00 3.60 9.75Q2.13 6.30 5.85 5.85Q6.30 2.13 9.75 3.60Z"/>"#);
icon!(OFFICIAL_TICK, "sr-official-tick", r#"<path fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" d="M8.3 12.2l2.6 2.6 4.9-5.3"/>"#);

// Details page.
icon!(BACK, "sr-back", r#"<path fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" d="M14.5 5.5 8 12l6.5 6.5"/>"#);
icon!(CHEVRON_DOWN, "sr-chev-down", r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d="M6 9.5l6 6 6-6"/>"#);
icon!(BELL, "sr-bell", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M6.5 16.5V11a5.5 5.5 0 0 1 11 0v5.5l1.5 1.5H5l1.5-1.5Z"/><path d="M10 20.5h4"/></g>"#);
icon!(BELL_OFF, "sr-bell-off", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M8.2 6.6A5.5 5.5 0 0 1 17.5 11v4M6.5 10.5v6L5 18h11"/><path d="M10 20.5h4M4.5 4.5l15 15"/></g>"#);
icon!(PALETTE, "sr-palette", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3.8a8.2 8.2 0 1 0 0 16.4c1.2 0 1.7-.8 1.7-1.6 0-1.3-1.1-1.6-1.1-2.7 0-.9.7-1.5 1.6-1.5h2.2a3.8 3.8 0 0 0 3.8-3.8c0-3.7-3.7-6.8-8.2-6.8Z"/><path d="M8 11v.1M10.5 7.8v.1M14.5 7.8v.1M16.7 10.6v.1"/></g>"#);
icon!(MEDIA, "sr-media", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect x="6.5" y="6.5" width="13" height="13" rx="2.5"/><path d="M4.5 15.5v-9a2 2 0 0 1 2-2h9"/><path d="m8.5 17.5 3.5-3.5 2 2 1.5-1.5 2.5 3"/></g>"#);
icon!(SHIELD, "sr-shield", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3.8 5.5 6.3v5.2c0 4.1 2.8 7.3 6.5 8.7 3.7-1.4 6.5-4.6 6.5-8.7V6.3L12 3.8Z"/><path d="m9.3 12.2 1.9 1.9 3.6-3.8"/></g>"#);
icon!(TIMER, "sr-timer", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4.5a7.5 7.5 0 1 1-5.3 2.2"/><path d="M12 8v4.5l2.5 1.5M4.5 4.5l15 15"/></g>"#);
icon!(PEOPLE, "sr-people", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><circle cx="9" cy="9" r="3.2"/><path d="M3.8 18.5c.6-2.8 2.6-4.3 5.2-4.3s4.6 1.5 5.2 4.3"/><path d="M15 6.2a3 3 0 0 1 0 5.6M17 14.6c1.6.6 2.7 1.9 3.1 3.9"/></g>"#);
icon!(SEARCH, "sr-search", r#"<g fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="11" cy="11" r="6"/><path d="m15.5 15.5 4 4"/></g>"#);

icon!(MIC, "sr-mic", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="3.5" width="6" height="11" rx="3"/><path d="M6 11.5a6 6 0 0 0 12 0M12 17.5v3"/></g>"#);
// Calls: the receiver put down (end, decline), a crossed microphone, the call made small or full.
icon!(HANGUP, "sr-hangup", r#"<path fill="currentColor" d="M2.9 13.6c5-5 13.2-5 18.2 0 .5.5.5 1.3 0 1.8l-1.7 1.7c-.4.4-1 .5-1.5.2l-2.6-1.4a1.2 1.2 0 0 1-.6-1.2l.2-2a11.3 11.3 0 0 0-5.8 0l.2 2c0 .5-.2 1-.6 1.2l-2.6 1.4c-.5.3-1.1.2-1.5-.2l-1.7-1.7c-.5-.5-.5-1.3 0-1.8Z"/>"#);
icon!(PHONE_FILL, "sr-phone-fill", r#"<path fill="currentColor" d="M8.2 4.5 6 4.6C5 4.7 4.3 5.6 4.5 6.6c1.2 6.6 6.3 11.7 12.9 12.9 1 .2 1.9-.5 2-1.5l.1-2.2a1 1 0 0 0-.7-1l-3-.9a1 1 0 0 0-1 .3l-1.3 1.4a12 12 0 0 1-4.9-4.9l1.4-1.3a1 1 0 0 0 .3-1l-.9-3a1 1 0 0 0-1-.7Z"/>"#);
// A camera: its body and lens hood (Signal's video glyph); off, struck through; filled for answering.
icon!(VIDEO, "sr-video", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"><rect x="3" y="6.5" width="12.5" height="11" rx="2.6"/><path d="M15.5 10.6l4.3-2.6c.5-.3 1.2 0 1.2.7v6.6c0 .7-.7 1-1.2.7l-4.3-2.6z"/></g>"#);
icon!(VIDEO_OFF, "sr-video-off", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M8 6.5h4.9c1.4 0 2.6 1.2 2.6 2.6v3.4M15.5 15.9a2.6 2.6 0 0 1-2.6 1.6H5.6C4.2 17.5 3 16.3 3 14.9V9.1c0-1 .5-1.8 1.3-2.2"/><path d="M15.5 10.6l4.3-2.6c.5-.3 1.2 0 1.2.7v6.6c0 .7-.7 1-1.2.7l-2.2-1.3M3.5 3.5l17 17"/></g>"#);
icon!(VIDEO_FILL, "sr-video-fill", r#"<path fill="currentColor" d="M5.6 6.5h7.3c1.4 0 2.6 1.2 2.6 2.6v5.8c0 1.4-1.2 2.6-2.6 2.6H5.6C4.2 17.5 3 16.3 3 14.9V9.1c0-1.4 1.2-2.6 2.6-2.6ZM16.5 10l3.3-2c.5-.3 1.2 0 1.2.7v6.6c0 .7-.7 1-1.2.7l-3.3-2z"/>"#);
icon!(MIC_OFF, "sr-mic-off", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M15 10V6.5a3 3 0 0 0-5.6-1.5M9 9v2.5a3 3 0 0 0 4.6 2.5"/><path d="M6 11.5a6 6 0 0 0 9.6 4.8M18 11.5c0 .7-.1 1.3-.3 1.9M12 17.5v3M4.5 4.5l15 15"/></g>"#);
icon!(PIP, "sr-pip", r#"<rect x="3.5" y="5" width="17" height="14" rx="2.5" fill="none" stroke="currentColor" stroke-width="1.7"/><rect x="12" y="11.5" width="6" height="5" rx="1" fill="currentColor"/>"#);
icon!(LIST, "sr-list", r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" d="M5 6.5h14M5 12h10M5 17.5h7"/>"#);
icon!(BOT, "sr-bot", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="7.5" width="16" height="11.5" rx="3"/><path d="M12 4v3.5M9 12.5h.01M15 12.5h.01M2.5 12v3M21.5 12v3"/></g>"#);
icon!(EXPAND, "sr-expand", r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d="M14 4.5h5.5V10M10 19.5H4.5V14M19.5 4.5l-6 6M4.5 19.5l6-6"/>"#);
icon!(CLOSE, "sr-close", r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" d="M7 7l10 10M17 7 7 17"/>"#);

icon!(VOLUME, "sr-volume", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M4.5 9.5h3l4-3.5v12l-4-3.5h-3Z"/><path d="M15 9a4 4 0 0 1 0 6M17.5 6.5a7.5 7.5 0 0 1 0 11"/></g>"#);
icon!(MUTED, "sr-muted", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M4.5 9.5h3l4-3.5v12l-4-3.5h-3Z"/><path d="m15 9.5 5 5M20 9.5l-5 5"/></g>"#);

icon!(BLOCK, "sr-block", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"><circle cx="12" cy="12" r="8"/><path d="m6.5 6.5 11 11"/></g>"#);
icon!(ARCHIVE, "sr-archive", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="5" width="16" height="4" rx="1"/><path d="M5.5 9v8.5A1.5 1.5 0 0 0 7 19h10a1.5 1.5 0 0 0 1.5-1.5V9M10 12.5h4"/></g>"#);

icon!(LEAVE, "sr-leave", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M13.5 5H7a1.5 1.5 0 0 0-1.5 1.5v11A1.5 1.5 0 0 0 7 19h6.5"/><path d="M10.5 12h9M16.5 8.5 20 12l-3.5 3.5"/></g>"#);

icon!(PHONE, "sr-phone", r#"<path fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" d="M8.2 4.5 6 4.6C5 4.7 4.3 5.6 4.5 6.6c1.2 6.6 6.3 11.7 12.9 12.9 1 .2 1.9-.5 2-1.5l.1-2.2a1 1 0 0 0-.7-1l-3-.9a1 1 0 0 0-1 .3l-1.3 1.4a12 12 0 0 1-4.9-4.9l1.4-1.3a1 1 0 0 0 .3-1l-.9-3a1 1 0 0 0-1-.7Z"/>"#);
icon!(POLL, "sr-poll", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"><path d="M5 7h9M5 12h14M5 17h6"/></g>"#);
icon!(AT, "sr-at", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"><circle cx="12" cy="12" r="3.4"/><path d="M15.4 12v1.3a2.35 2.35 0 0 0 4.7 0V12a8.1 8.1 0 1 0-3.2 6.45"/></g>"#);
icon!(HASH, "sr-hash", r#"<path fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" d="M10 4.5 8.5 19.5M15.5 4.5 14 19.5M5.5 9.25h14M4.5 14.75h14"/>"#);
icon!(PERSON, "sr-person", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="9" r="3.5"/><path d="M5.5 19c.8-3.2 3.3-5 6.5-5s5.7 1.8 6.5 5"/></g>"#);
icon!(ONCE, "sr-once", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3.5a8.5 8.5 0 1 0 8.5 8.5" stroke-dasharray="2.4 2.6"/><path d="M20.5 12A8.5 8.5 0 0 0 12 3.5"/><path d="M10.5 9.5 12.5 8v8"/></g>"#);

icon!(HOURGLASS, "sr-hourglass", r#"<g fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M7 4.5h10M7 19.5h10"/><path d="M8 4.5c0 4 4 4.5 4 7.5s-4 3.5-4 7.5M16 4.5c0 4-4 4.5-4 7.5s4 3.5 4 7.5"/></g>"#);

icon!(PIN, "sr-pin", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M14.5 4.5 19.5 9.5 16 11l-3.5 3.5.5 4-2 1-3-3-4 4M10 9.5 13 6l.5-1.5"/><path d="m8 12 4 4"/></g>"#);
// Shows or hides the chat list.
icon!(SIDEBAR, "sr-sidebar", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"><rect x="3.5" y="5" width="17" height="14" rx="3"/><path d="M9.5 5v14"/></g>"#);
// The chat's own menu, at the top right.
icon!(MORE, "sr-more", r#"<g fill="currentColor"><circle cx="6" cy="12" r="1.7"/><circle cx="12" cy="12" r="1.7"/><circle cx="18" cy="12" r="1.7"/></g>"#);
icon!(CHEVRON_RIGHT, "sr-chev-right", r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d="M9.5 6l6 6-6 6"/>"#);
icon!(TICK, "sr-tick", r#"<path fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" d="M5.5 12.5l4.2 4.2 8.8-9.4"/>"#);
icon!(UNREAD, "sr-unread", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"><path d="M12 4.5c4.6 0 8 2.9 8 6.6s-3.4 6.6-8 6.6c-.9 0-1.8-.1-2.6-.3L5.5 19.5l1-3.4C5 14.9 4 13.1 4 11.1 4 7.4 7.4 4.5 12 4.5Z"/></g><circle cx="18.5" cy="5.5" r="2.8" fill="currentColor"/>"#);
// The message menu (Telegram-like: a reaction strip over these rows).
icon!(REPLY, "sr-reply", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M9.5 14.5 5 10l4.5-4.5"/><path d="M5 10h9a5 5 0 0 1 5 5v3.5"/></g>"#);
icon!(FORWARD, "sr-forward", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M14.5 14.5 19 10l-4.5-4.5"/><path d="M19 10h-9a5 5 0 0 0-5 5v3.5"/></g>"#);
icon!(COPY, "sr-copy", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="10.5" height="10.5" rx="2"/><path d="M15 9V6.5a2 2 0 0 0-2-2H6.5a2 2 0 0 0-2 2V13a2 2 0 0 0 2 2H9"/></g>"#);
icon!(SELECT, "sr-select", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="8.5"/><path d="m8.5 12.2 2.4 2.4 4.6-5"/></g>"#);
icon!(INFO, "sr-info", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"><circle cx="12" cy="12" r="8.5"/><path d="M12 11v5.5M12 7.8v.1"/></g>"#);
icon!(TRASH, "sr-trash", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M4.5 7h15M10 4.5h4"/><path d="M6.5 7l.8 11.1a1.5 1.5 0 0 0 1.5 1.4h6.4a1.5 1.5 0 0 0 1.5-1.4L17.5 7M10 10.5v5.5M14 10.5v5.5"/></g>"#);
icon!(SAVE, "sr-save", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4.5v10M7.5 10.5 12 15l4.5-4.5"/><path d="M5 19.5h14"/></g>"#);
icon!(UNPIN, "sr-unpin", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M14.5 4.5 19.5 9.5 16 11l-3.5 3.5.5 4-2 1-3-3-4 4M10 9.5 13 6l.5-1.5"/><path d="M4.5 4.5l15 15"/></g>"#);

// Photo viewer.
icon!(TURN_LEFT, "sr-turn-left", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M5.5 9.5A7 7 0 1 1 6 16"/><path d="M5 5v4.5h4.5"/></g>"#);
icon!(TURN_RIGHT, "sr-turn-right", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M18.5 9.5A7 7 0 1 0 18 16"/><path d="M19 5v4.5h-4.5"/></g>"#);
icon!(EXTERNAL, "sr-external", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M13.5 5.5h5v5M18.5 5.5 11 13"/><path d="M16.5 14v3.5a1.5 1.5 0 0 1-1.5 1.5H7a1.5 1.5 0 0 1-1.5-1.5V9.5A1.5 1.5 0 0 1 7 8h3.5"/></g>"#);
icon!(ZOOM_IN, "sr-zoom-in", r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" d="M12 6v12M6 12h12"/>"#);
icon!(ZOOM_OUT, "sr-zoom-out", r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" d="M6 12h12"/>"#);

// Picker categories (stroke icons on the 24 grid).
icon!(CAT_RECENT, "sr-cat-recent", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="8.5"/><path d="M12 7.5V12l3 2"/></g>"#);
icon!(CAT_SMILEY, "sr-cat-smiley", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"><circle cx="12" cy="12" r="8.5"/><path d="M8.5 14c.9 1.3 2.1 2 3.5 2s2.6-.7 3.5-2M9.3 9.6v.6M14.7 9.6v.6"/></g>"#);
icon!(CAT_ANIMAL, "sr-cat-animal", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M7 9.5 5.5 5 9.5 7M17 9.5 18.5 5 14.5 7"/><path d="M5.5 13.5c0-3.6 2.9-6.5 6.5-6.5s6.5 2.9 6.5 6.5S15.6 20 12 20s-6.5-2.9-6.5-6.5Z"/><path d="M9.5 12.5v.5M14.5 12.5v.5M11 16h2"/></g>"#);
icon!(CAT_FOOD, "sr-cat-food", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M4 12h16c0 4.1-3.6 7.5-8 7.5S4 16.1 4 12Z"/><path d="M9 9c0-1.2 1-1.5 1-3M13 9c0-1.2 1-1.5 1-3"/></g>"#);
icon!(CAT_ACTIVITY, "sr-cat-activity", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"><circle cx="12" cy="12" r="8.5"/><path d="M5.5 6.5c3.5 2 5.5 5.5 5.5 13M18.5 6.5c-3.5 2-5.5 5.5-5.5 13M3.8 13.5C9 11 15 11 20.2 13.5"/></g>"#);
icon!(CAT_TRAVEL, "sr-cat-travel", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M5 16.5V12l1.8-4.2A2 2 0 0 1 8.6 6.5h6.8a2 2 0 0 1 1.8 1.3L19 12v4.5H5Z"/><path d="M5 12h14M7 16.5V19M17 16.5V19"/><path d="M8 14.2h.5M15.5 14.2h.5"/></g>"#);
icon!(CAT_OBJECT, "sr-cat-object", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M9 16.5c0-1.6-3-3.2-3-6.5a6 6 0 1 1 12 0c0 3.3-3 4.9-3 6.5H9Z"/><path d="M9.5 19.5h5"/></g>"#);
icon!(CAT_SYMBOL, "sr-cat-symbol", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect x="4.5" y="4.5" width="15" height="15" rx="3"/><path d="M8 9.5h3M9.5 8v3M13.5 9.5h3M8 14.5l3 3M11 14.5l-3 3M15 14v.1M15 17v.1"/></g>"#);
icon!(CAT_FLAG, "sr-cat-flag", r#"<g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M6 20.5V4.5"/><path d="M6 5c4-2 6 2 12 0v8c-6 2-8-2-12 0"/></g>"#);

// Message delivery states: Signal-Desktop's own icons (images/icons/v3/message_status,
// AGPL-3.0), 18×12 / 12×12, centred on an 18-point square.
pub static SENDING: Icon = Icon { name: "sr-st-sending", view: 18.0, body: r#"<g transform="translate(3 3)" fill="currentColor"><path d="M6.188 1.104a4.858 4.858 0 0 0-.376 0 .55.55 0 1 1-.042-1.1c.153-.006.307-.005.461 0a.55.55 0 1 1-.043 1.1ZM8.055.922a.55.55 0 0 1 .743-.23c.136.072.27.149.4.231a.55.55 0 1 1-.587.93 4.86 4.86 0 0 0-.326-.188.55.55 0 0 1-.23-.743Zm-4.11.001a.55.55 0 0 1-.23.743c-.112.059-.22.121-.326.188a.55.55 0 1 1-.586-.931 5.45 5.45 0 0 1 .4-.23.55.55 0 0 1 .742.23Zm6.374 1.707a.55.55 0 0 1 .758.173c.082.13.159.263.23.4a.55.55 0 1 1-.973.512 4.858 4.858 0 0 0-.188-.327.55.55 0 0 1 .173-.758Zm-8.637 0a.55.55 0 0 1 .172.76c-.068.106-.13.215-.189.325a.55.55 0 0 1-.973-.513c.072-.136.149-.27.232-.4a.55.55 0 0 1 .758-.172ZM.576 5.24a.55.55 0 0 1 .528.572 4.858 4.858 0 0 0 0 .377.55.55 0 1 1-1.1.042 5.958 5.958 0 0 1 0-.462.55.55 0 0 1 .572-.528Zm10.849 0a.55.55 0 0 1 .57.53c.007.153.007.307 0 .461a.55.55 0 0 1-1.099-.043 4.873 4.873 0 0 0 0-.377.55.55 0 0 1 .53-.57ZM.923 8.055a.55.55 0 0 1 .743.23c.059.112.121.22.188.327a.55.55 0 1 1-.931.585 5.955 5.955 0 0 1-.23-.4.55.55 0 0 1 .23-.742Zm10.155 0a.55.55 0 0 1 .23.743 5.994 5.994 0 0 1-.231.4.55.55 0 0 1-.93-.587 5.08 5.08 0 0 0 .188-.326.55.55 0 0 1 .743-.23ZM2.63 10.318a.55.55 0 0 1 .76-.172c.106.068.215.13.325.189a.55.55 0 1 1-.513.973 5.952 5.952 0 0 1-.4-.232.55.55 0 0 1-.171-.758Zm6.74.001a.55.55 0 0 1-.172.758 5.45 5.45 0 0 1-.4.23.55.55 0 1 1-.512-.973c.111-.059.22-.121.326-.188a.55.55 0 0 1 .758.173Zm-4.129 1.105a.55.55 0 0 1 .571-.528c.126.005.252.005.377 0a.55.55 0 1 1 .042 1.1 5.975 5.975 0 0 1-.462 0 .55.55 0 0 1-.528-.572Z"/></g>"# };
pub static CHECK: Icon = Icon { name: "sr-st-sent", view: 18.0, body: r#"<g transform="translate(3 3)" fill="currentColor"><path d="M8.462 4.299a.55.55 0 0 0-.924-.598L5.217 7.29 4.19 5.92a.55.55 0 0 0-.88.66l1.5 2a.55.55 0 0 0 .902-.031l2.75-4.25Z"/><path fill-rule="evenodd" clip-rule="evenodd" d="M6 0a6 6 0 1 0 0 12A6 6 0 0 0 6 0ZM1.1 6a4.9 4.9 0 1 1 9.8 0 4.9 4.9 0 0 1-9.8 0Z"/></g>"# };
pub static CHECK2: Icon = Icon { name: "sr-st-delivered", view: 18.0, body: r#"<g transform="translate(0 3)" fill="currentColor"><path d="M6 0c.67 0 1.316.11 1.918.313-.36.26-.695.552-1 .873a4.9 4.9 0 1 0 0 9.628c.305.321.64.614 1 .873A6 6 0 1 1 6 0Z"/><path d="m4.19 5.92.899 1.199c.09.556.244 1.09.456 1.595a.55.55 0 0 1-.735-.134l-1.5-2a.55.55 0 0 1 .88-.66Zm10.109-2.382a.55.55 0 0 1 .163.76l-2.75 4.25a.55.55 0 0 1-.902.032l-1.5-2a.55.55 0 0 1 .88-.66l1.027 1.369 2.321-3.588a.55.55 0 0 1 .76-.163Z"/><path fill-rule="evenodd" clip-rule="evenodd" d="M6 6a6 6 0 1 1 12 0A6 6 0 0 1 6 6Zm6-4.9a4.9 4.9 0 1 0 0 9.8 4.9 4.9 0 0 0 0-9.8Z"/></g>"# };
pub static READ: Icon = Icon { name: "sr-st-read", view: 18.0, body: r#"<g transform="translate(0 3)" fill="currentColor"><path d="M6 .25c.688 0 1.348.12 1.96.342A6.74 6.74 0 0 0 5.34 7.1l-.123.189L4.19 5.92a.55.55 0 1 0-.88.66l1.5 2a.55.55 0 0 0 .902-.031l.022-.034a6.77 6.77 0 0 0 2.225 2.893A5.75 5.75 0 1 1 6 .25Z"/><path fill-rule="evenodd" clip-rule="evenodd" d="M12 .25a5.75 5.75 0 1 0 0 11.5 5.75 5.75 0 0 0 0-11.5Zm2.299 3.288a.55.55 0 0 1 .163.76l-2.75 4.25a.55.55 0 0 1-.902.032l-1.5-2a.55.55 0 1 1 .88-.66l1.027 1.369 2.321-3.588a.55.55 0 0 1 .76-.163Z"/></g>"# };
