// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 River Gleichsner and the Prismo contributors
//! A script can be anybody's, so none may reach the computer's files or programs.

use wish::Runtime;

fn eval(line: &str) -> String {
    Runtime::new().eval(line).unwrap_or_else(|t| t.to_string())
}

#[test]
fn no_files_and_no_programs() {
    for ask in [
        "io.open('/etc/hosts')",
        "io.lines('/etc/hosts')",
        "io.popen('echo hello')",
        "io.write('hello')",
        "os.execute('echo hello')",
        "os.remove('song.prismo')",
        "os.rename('a', 'b')",
        "os.getenv('HOME')",
        "os.tmpname()",
        "os.exit()",
        "package.loadlib('libc.so.6', 'system')",
        "package.loaded.io",
        "debug.getregistry()",
        "debug.sethook()",
        "require('io')",
        "dofile('/etc/hosts')",
        "loadfile('/etc/hosts')",
    ] {
        let said = eval(ask);
        let name = ask.split('(').next().unwrap().trim_end_matches(".io");
        assert!(said.contains(&format!("{name} isn't in Wish")), "{ask}: {said}");
        assert!(said.contains("can't open files or run programs"), "{ask}: {said}");
    }
}

/// Nothing a script can get to leads to what was left out, however far it looks.
#[test]
fn nothing_leads_to_them() {
    let mut w = Runtime::new();
    w.run(
        r#"
        local seen, found = {}, {}
        local function look(v, path)
          if type(v) ~= "table" or seen[v] then return end
          seen[v] = true
          look(getmetatable(v), path .. "<meta>")
          for k, x in next, v do
            local name = tostring(k)
            for _, bad in ipairs({"execute", "popen", "open", "remove_file", "rename", "getenv", "tmpname", "exit",
                                  "loadlib", "searchpath", "getregistry", "sethook", "setupvalue"}) do
              if name == bad then found[#found + 1] = path .. "." .. name end
            end
            look(x, path .. "." .. name)
          end
        end
        look(_G, "_G")
        look(getmetatable(""), "text")
        all_found = table.concat(found, ", ")
        "#,
        "test",
    )
    .unwrap();
    assert_eq!(w.eval("'found: ' .. all_found").unwrap(), "found: ");
}

#[test]
fn code_that_isnt_words_is_refused() {
    assert_eq!(eval("load('return 1 + 1')()"), "2");
    assert_eq!(eval("load('return x', 'mine', 't', {x = 7})()"), "7");
    assert_eq!(eval("load(string.dump(function() return 1 end)) == nil"), "true");
    // (Asking for it by name doesn't help.)
    assert_eq!(eval("load(string.dump(function() return 1 end), 'mine', 'b') == nil"), "true");
}

#[test]
fn whats_harmless_is_still_there() {
    assert_eq!(eval("type(os.time()) .. type(os.clock()) .. type(os.date('%Y'))"), "numbernumberstring");
    assert_eq!(eval("math.floor(2.5) .. ('ab'):upper() .. utf8.char(65) .. table.concat({1, 2})"), "2ABA12");
    assert_eq!(eval("select(2, coroutine.resume(coroutine.create(function() return 5 end)))"), "5");
}
