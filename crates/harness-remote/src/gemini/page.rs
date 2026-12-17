//! The approval page Gemini opens during sign-in: the user types the 8-digit code Harness shows.

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

const STYLE: &str = "body{font:16px system-ui,sans-serif;background:#0f1115;color:#e8e8ea;display:flex;\
min-height:100vh;align-items:center;justify-content:center;margin:0}main{max-width:380px;padding:32px;\
background:#171a21;border-radius:16px}h1{font-size:20px;margin:0 0 12px}p{color:#a9adb7;line-height:1.5}\
input{font:28px ui-monospace,monospace;letter-spacing:6px;width:100%;box-sizing:border-box;padding:12px;\
border-radius:10px;border:1px solid #333a46;background:#0f1115;color:#fff;text-align:center}\
button{margin-top:16px;width:100%;padding:12px;border:0;border-radius:10px;background:#4f7cff;color:#fff;\
font-size:16px}.err{color:#ff8080}";

/// The code form; `error` is shown above it after a wrong code.
pub(crate) fn form(request_id: &str, error: Option<&str>) -> String {
    let error = error.map_or_else(String::new, |e| {
        format!("<p class=\"err\">{}</p>", escape(e))
    });
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" \
         content=\"width=device-width,initial-scale=1\"><title>Connect an AI app to Harness</title><style>{STYLE}</style>\
         </head><body><main><h1>Connect an AI app to Harness</h1><p>ChatGPT or Gemini wants to work in your \
         Harness project. Enter the 8-digit code shown in Harness (Settings → Remote → Web AI apps, or the \
         notification).</p><p>Only continue if you opened this page from ChatGPT or Gemini yourself.</p>{error}\
         <form method=\"post\" action=\"approve\"><input type=\"hidden\" name=\"request_id\" value=\"{}\">\
         <input name=\"code\" inputmode=\"numeric\" autocomplete=\"one-time-code\" maxlength=\"12\" required \
         autofocus><button type=\"submit\">Approve</button></form></main></body></html>",
        escape(request_id)
    )
}

/// A page without a form (expired, locked, bad request).
pub(crate) fn closed(message: &str) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" \
         content=\"width=device-width,initial-scale=1\"><title>Harness</title><style>{STYLE}</style></head>\
         <body><main><h1>Harness</h1><p>{}</p></main></body></html>",
        escape(message)
    )
}
