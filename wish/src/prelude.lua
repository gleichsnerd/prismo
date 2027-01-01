-- SPDX-License-Identifier: GPL-3.0-or-later
-- Copyright (C) 2026 River Gleichsner and the Prismo contributors
-- Wish's modules, in Lua over a few primitives the runtime provides (__note, __param, __call,
-- __log, __params, __factory, __tracks, __rand and those for what goes wrong). Loaded once into every runtime.

-- ---- what goes wrong -------------------------------------------------------------------------
-- __fail stops the script at the line that called into here; __warn says so and carries on.
-- Each takes what's the matter, and what to try.

local caught = xpcall

-- ---- what's left out -------------------------------------------------------------------------
-- A script may be somebody else's, so none can open files or run programs. What Lua has for that
-- isn't here, and says so when it's asked for.

local function left_out(name)
  __fail(name .. " isn't in Wish", "Scripts can't open files or run programs, so that anyone's are safe to run")
end

local function without(name, kept)
  return setmetatable(kept, {__index = function(_, k) left_out(name .. "." .. tostring(k)) end})
end

io = without("io", {})
os = without("os", {time = os.time, clock = os.clock, date = os.date})
package = without("package", {})
debug = without("debug", {})
for _, name in ipairs({"require", "dofile", "loadfile"}) do
  _G[name] = function() left_out(name) end
end

-- Code made by a script is read as words, never as bytes made ready for Lua, which can break out of it.
local read = load
function load(code, name, _, ...)
  return read(code, name, "t", ...)
end

-- a value as it's talked about
local function shown(v)
  if v == nil then return "nothing (nil)" end
  if type(v) == "string" then return '"' .. v .. '"' end
  if type(v) == "table" then return "a list or table" end
  if type(v) == "function" then return "a function" end
  return tostring(v)
end

local function meant(word, names, otherwise)
  local n = __near(tostring(word), names)
  return n and "Did you mean " .. n .. "?" or otherwise
end

local function number(v, what, example)
  local n = tonumber(v)
  if not n or n ~= n or n == math.huge or n == -math.huge then
    __fail(what .. " has to be a number, and this is " .. shown(v), example and "For example: " .. example)
  end
  return n
end

local function above(v, least, what, example)
  v = number(v, what, example)
  if v <= least then
    __fail(what .. " has to be more than " .. least .. ", and this is " .. shown(v), example and "For example: " .. example)
  end
  return v
end

local function func(v, what, example)
  if type(v) ~= "function" then
    __fail(what .. " has to be a function, and this is " .. shown(v), "For example: " .. example)
  end
  return v
end

local function name_of(v, what, example)
  if type(v) ~= "string" then
    __fail(what .. " goes in quotes, and this is " .. shown(v), "For example: " .. example)
  end
  return v
end

-- what goes in braces after the rest: only what's known, and numbers
local other_names = {velocity = "vel", volume = "vel", length = "len", duration = "len", dur = "len", time = "at"}
local function options(opts, fn, known)
  if opts == nil then return {} end
  if type(opts) ~= "table" then
    __fail("The options of " .. fn .. " go in braces, and this is " .. shown(opts), "For example: {" .. known[1] .. " = 0.5}")
  end
  for k, v in pairs(opts) do
    local is = false
    for _, n in ipairs(known) do is = is or n == k end
    if is then
      number(v, tostring(k), "{" .. k .. " = 0.5}")
    else
      local list = table.concat(known, ", ")
      local other = other_names[k]
      if other and not (", " .. list .. ","):find(", " .. other .. ",", 1, true) then other = nil end
      __warn(fn .. " has no option called " .. tostring(k),
        other and "Did you mean " .. other .. "?" or meant(k, known, "It has " .. list))
    end
  end
  return opts
end

-- Wish's own functions, so that a name that isn't one is said at once, and one that is can't be
-- lost by writing seq.tempo = 120.
local function module(name, own)
  local all, theirs = {}, {}
  for k, f in pairs(own) do
    if k:sub(1, 2) ~= "__" then
      all[#all + 1] = name .. "." .. k
      own[k] = function(...)
        if select("#", ...) > 0 and rawequal((...), theirs) then
          __fail(name .. ":" .. k .. " is written with a dot", "Write " .. name .. "." .. k)
        end
        return f(...)
      end
    end
  end
  table.sort(all)
  local built = {}
  for k in pairs(own) do built[k] = true end
  return setmetatable(theirs, {
    __index = function(_, k)
      local v = own[k]
      if v == nil then
        __fail("There's nothing called " .. name .. "." .. tostring(k),
          meant(name .. "." .. tostring(k), all, "There's " .. __listed(all)))
      end
      return v
    end,
    __newindex = function(_, k, v)
      if built[k] then
        __fail(name .. "." .. k .. " is something to call, not to set",
          "Write " .. name .. "." .. k .. "(" .. (type(v) == "number" and tostring(v) or "…") .. ")")
      end
      own[k] = v
    end,
  })
end

-- and the same for what's written with a colon
local function methods(name, own, is)
  for k, f in pairs(own) do
    own[k] = function(self, ...)
      if not is(self) then
        __fail(name .. "." .. k .. " is written with a colon", "Write " .. name .. ":" .. k .. "(…)")
      end
      return f(self, ...)
    end
  end
  return own
end

local function names_in(t, name)
  local o = {}
  for k in pairs(t) do o[#o + 1] = name .. k end
  table.sort(o)
  return o
end

-- What's gone on too long isn't to be caught, or it'd never stop.
local function let_go(ok, ...)
  if not ok and __late() then error((...), 0) end
  return ok, ...
end
for _, of in ipairs({{_G, "pcall"}, {_G, "xpcall"}, {coroutine, "resume"}}) do
  local f = of[1][of[2]]
  of[1][of[2]] = function(...) return let_go(f(...)) end
end

-- ---- notes and tracks --------------------------------------------------------------------------

local note_names = {c = 0, d = 2, e = 4, f = 5, g = 7, a = 9, b = 11}

-- A key from a number or a name: "c3" is 60, "a#2" 58, "eb1" 39.
function key(x)
  if type(x) == "number" then return math.floor(number(x, "A note")) end
  if type(x) ~= "string" then
    __fail("A note is a name or a number, and this is " .. shown(x), 'For example: "c3" or 60')
  end
  local l, acc, oct = x:lower():match("^%s*([a-g])([#b]?)(-?%d+)%s*$")
  if not l then
    if x:lower():match("^%s*[a-g][#b]?%s*$") then
      __fail(shown(x) .. " needs a number to say how high it is", '"' .. x .. '3" is near the middle')
    end
    __fail(shown(x) .. " isn't a note", 'A note is a letter from a to g, # or b if it needs one, and a number: "c3" or "f#2"')
  end
  local k = note_names[l] + (oct + 2) * 12 -- c3 = 60 (the Prismo/Ableton convention)
  if acc == "#" then k = k + 1 elseif acc == "b" then k = k - 1 end
  return math.floor(k)
end

print = function(...)
  local parts = {}
  for i = 1, select("#", ...) do
    local v = select(i, ...)
    parts[#parts + 1] = type(v) == "error" and __words(v) or tostring(v)
  end
  __log(table.concat(parts, "  "))
end

-- said when a track isn't there: what's nearest, or what there is
local function no_track(name)
  local all = __track_names(false)
  local add = "host.add(" .. shown(name) .. ', "Prism · Pluck") makes one'
  local near = __near(name, all)
  return "There's no track called " .. name,
    near and "Did you mean " .. shown(near) .. "?"
      or (#all == 0 and "The song has no tracks yet. " or "There's " .. __listed(all) .. ". ") .. add
end

local function track_name(x)
  if type(x) == "table" and rawget(x, "__track") then return rawget(x, "__track") end
  if type(x) == "string" then return x end
  __fail("This needs a track, and this is " .. shown(x), 'Give its name first: "Bass"')
end

-- a track to change
local function track_there(x)
  local name = track_name(x)
  if not __kind(name) then __warn(no_track(name)) end
  return name
end

-- a track to play on
local function player(x)
  local name = track_name(x)
  local kind = __kind(name)
  if not kind then
    __warn(no_track(name))
  elseif kind ~= "instrument" then
    __warn(name .. " doesn't play notes", "It's for " .. (kind == "audio" and "recordings" or "other tracks to go through")
      .. ". " .. (#__track_names(true) > 0 and "Those that do: " .. __listed(__track_names(true)) or 'host.add("Notes", "Prism · Pluck") makes one that does'))
  end
  return name
end

-- one of the controls of a track's sound
local function control(x, id)
  local name = track_there(x)
  id = name_of(id, "The control", '"f1_cutoff"')
  local near = __control(name, id)
  if near then
    local own = id == "volume" or id == "pan" or id == "mute" or id == "solo" or id == "shift"
    __warn(name .. "'s sound has no control called " .. id,
      own and "Write host.track(" .. shown(name) .. ")." .. id .. " = …"
        or near ~= "" and "Did you mean " .. near .. "?" or "patch.params() lists a synth's")
  end
  return name, id
end

-- ---- patterns ------------------------------------------------------------------------------

local own_pattern = {}

-- what each list of steps was read from, and where in it each step is
local written = setmetatable({}, {__mode = "k"})

local function list_of(t, fn)
  if type(t) == "string" then __fail(fn .. " works on a list, and this is text", "pattern.parse turns it into one") end
  if type(t) ~= "table" then __fail(fn .. " works on a list, and this is " .. shown(t)) end
  return t
end

-- k hits spread over n steps (Bjorklund), rotated by r
function own_pattern.euclid(k, n, r)
  k, n = number(k, "How many hits", "pattern.euclid(3, 8)"), above(n, 0, "How many steps", "pattern.euclid(3, 8)")
  r = r and number(r, "How far round", "pattern.euclid(3, 8, 2)") or 0
  local out, bucket = {}, 0
  for i = 1, n do
    bucket = bucket + k
    if bucket >= n then bucket = bucket - n; out[i] = true else out[i] = false end
  end
  -- start on a hit
  local first = 1
  for i = 1, n do if out[i] then first = i; break end end
  local rot = {}
  for i = 1, n do rot[i] = out[((i - 1 + first - 1 + r) % n) + 1] end
  return rot
end

function own_pattern.rev(t)
  local o = {}
  for i = #list_of(t, "pattern.rev"), 1, -1 do o[#o + 1] = t[i] end
  return o
end

function own_pattern.rotate(t, n)
  local o, len = {}, #list_of(t, "pattern.rotate")
  n = number(n, "How far round", "pattern.rotate(list, 1)")
  for i = 1, len do o[i] = t[((i - 1 + n) % len) + 1] end
  return o
end

-- "c4 e4 [g4 a4] ~ c5": a list of steps; a step is a key, false (a rest), or a list (a
-- group played within its step)
function own_pattern.parse(s)
  if type(s) ~= "string" then __fail("Steps are text, and this is " .. shown(s), 'For example: "c3 ~ e3 g3"') end
  local pos = 1
  local function list(close)
    local out, at = {}, {}
    written[out] = {text = s, at = at}
    while true do
      local _, e = s:find("^%s*", pos); pos = e + 1
      local c = s:sub(pos, pos)
      if c == "" then
        if close then __fail("A [ in these steps is never closed: " .. shown(s), "Put a ] where the group finishes") end
        return out
      elseif c == "]" then
        if not close then __fail("These steps have a ] with no [ before it: " .. shown(s), "Put a [ where the group starts") end
        pos = pos + 1
        return out
      elseif c == "[" then
        pos = pos + 1
        out[#out + 1] = list(true)
      else
        local tok = s:match("^[^%s%[%]]+", pos)
        at[#out + 1] = pos - 1
        pos = pos + #tok
        if tok == "~" or tok == "." then out[#out + 1] = false
        elseif tok:match("^[-_xX*]+$") then
          __fail(shown(tok) .. " isn't a note or a rest", "A rest is ~, and a note is like c3")
        else out[#out + 1] = key(tonumber(tok) or tok) end
      end
    end
  end
  return list(false)
end

pattern = module("pattern", own_pattern)

-- ---- the cursor a loop is called with --------------------------------------------------------

local cursor, Cursor = {}, {}

function cursor:wait(beats) self.pos = self.pos + number(beats, "How long to wait", "t:wait(1)"); return self end
function cursor:at(beat) self.pos = self.start + number(beat, "The beat", "t:at(2)"); return self end
function cursor:play(track, k, opts)
  local name = player(track)
  opts = options(opts, "t:play", {"len", "vel", "at"})
  if k == nil then __fail("There's no note here to play", "It goes after the track: t:play(" .. shown(name) .. ', "c3")') end
  local function go(x)
    if type(x) == "table" then
      for _, y in ipairs(x) do go(y) end
    else
      __note(name, self.pos + (opts.at or 0), key(x), opts.vel or 0.8, opts.len or 0.25, 0, x)
    end
  end
  go(k)
  return self
end
function cursor:set(track, id, value)
  local name
  name, id = control(track, id)
  __param(name, id, number(value, "What to set " .. id .. " to", 't:set("Bass", "f1_cutoff", 800)'), self.pos)
  return self
end
function cursor:ramp(track, id, from, to, opts)
  local name
  name, id = control(track, id)
  from = number(from, "Where it starts", 't:ramp("Bass", "f1_cutoff", 300, 2400)')
  to = number(to, "Where it finishes", 't:ramp("Bass", "f1_cutoff", 300, 2400)')
  opts = options(opts, "t:ramp", {"over", "steps"})
  local over, steps = opts.over or self.period, above(opts.steps or 16, 0, "steps", "{steps = 16}")
  for i = 0, steps do
    __param(name, id, from + (to - from) * i / steps, self.pos + over * i / steps)
  end
  return self
end
function cursor:chance(p) return __rand() < number(p, "The chance", "t:chance(0.5)") end
function cursor:rand(a, b)
  if a == nil then return __rand() end
  a = number(a, "The lowest", "t:rand(0.4, 0.8)")
  if b == nil then a, b = 0, a end
  return a + (number(b, "The highest", "t:rand(0.4, 0.8)") - a) * __rand()
end
function cursor:pick(list)
  if type(list) ~= "table" or #list == 0 then
    __fail("There's nothing here to pick from", 'Give it a list, in braces: t:pick({"c3", "e3"})')
  end
  return list[math.min(math.floor(__rand() * #list) + 1, #list)]
end
-- true on every nth time round (from the first)
function cursor:every(n, offset)
  n = above(n, 0, "How often", "t:every(4)")
  return (self.n - (offset and number(offset, "The offset", "t:every(4, 3)") or 0)) % n == 0
end
-- play a pattern (a string in the mini-notation, or a parsed list) across the loop's period
function cursor:steps(track, pat, opts)
  local name = player(track)
  if type(pat) ~= "table" then
    if type(pat) ~= "string" then
      __fail("There are no steps here to play", "They go after the track: t:steps(" .. shown(name) .. ', "c3 ~ e3 g3")')
    end
    pat = pattern.parse(pat)
  end
  opts = options(opts, "t:steps", {"len", "vel", "over"})
  local function go(list, start, span)
    local step = span / #list
    local from = written[list]
    for i, x in ipairs(list) do
      local at = start + (i - 1) * step
      if type(x) == "table" then go(x, at, step)
      elseif x then
        __note(name, at, key(x), opts.vel or 0.8, (opts.len or 0.9) * step, 1, from and from.text or x, from and from.at[i])
      end
    end
  end
  go(pat, self.pos, opts.over or self.period)
  return self
end
-- a euclidean rhythm on one key across the period
function cursor:euclid(track, k, hits, steps, opts)
  local name, note = player(track), k
  k = key(k)
  opts = options(opts, "t:euclid", {"rotate", "len", "vel", "over"})
  local p = pattern.euclid(hits, steps, opts.rotate)
  local step = (opts.over or self.period) / steps
  for i, on in ipairs(p) do
    if on then __note(name, self.pos + (i - 1) * step, k, opts.vel or 0.8, (opts.len or 0.5) * step, 2, note) end
  end
  return self
end

methods("t", cursor, function(t) return type(t) == "table" and getmetatable(t) == Cursor end)
local cursor_names = names_in(cursor, "t:")
function Cursor.__index(_, k)
  local f = cursor[k]
  if f == nil then
    __fail("There's nothing called t:" .. tostring(k), meant("t:" .. tostring(k), cursor_names, "There's " .. __listed(cursor_names)))
  end
  return f
end

-- ---- seq: time -----------------------------------------------------------------------------

local own_seq = {}
local loops, order = {}, {}

-- a beat of the song, to put something at
local function a_beat(beat, what, example)
  beat = number(beat, what, example)
  if beat < 0 then __fail(what .. " is counted from 0, and this is " .. shown(beat), "For example: " .. example) end
  return beat
end

-- how fast it goes, from a beat on: at once, or getting there little by little from the one before
local function go_at(fn, bpm, from, opts)
  local example = fn .. "(90, 32, {smooth = true})"
  bpm = above(bpm, 0, "The tempo", fn .. "(120)")
  from = a_beat(from == nil and 0 or from, "Where a tempo starts", example)
  if opts ~= nil and type(opts) ~= "table" then
    __fail("The options of " .. fn .. " go in braces, and this is " .. shown(opts), "For example: {smooth = true}")
  end
  for k in pairs(opts or {}) do
    if k ~= "smooth" then __warn(fn .. " has no option called " .. tostring(k), "It has smooth") end
  end
  local smooth = opts and opts.smooth
  if smooth and from == 0 then
    __fail("The tempo the song begins with has none before it to come from", "Say where it gets there: " .. example)
  end
  __call("tempo", math.max(20, math.min(400, bpm)), from, smooth)
end
function own_seq.tempo(bpm, from, opts) go_at("seq.tempo", bpm, from, opts) end

-- how late the sixteenths between the eighths are, or how late they've been set to be
function own_seq.swing(amount)
  if amount == nil then return __swing() end
  local example = "seq.swing(0.5)"
  amount = number(amount, "The swing", example)
  if amount < 0 or amount > 1 then
    __fail("The swing goes from 0 to 1, and this is " .. shown(amount), "0 is straight and 1 is a triplet. For example: " .. example)
  end
  __call("swing", amount)
end

-- a named loop, called each period with a cursor; redefining it takes over at its next period
function own_seq.loop(name, opts, fn)
  local example = 'seq.loop("bass", {every = 4}, function(t) … end)'
  name = name_of(name, "A loop's name", example)
  if type(opts) == "function" then fn, opts = opts, {} end
  if type(opts) == "number" then __fail("How often a loop goes round is in braces", "Write {every = " .. opts .. "}") end
  opts = options(opts, "seq.loop", {"every", "offset"})
  fn = func(fn, "What a loop does", example)
  local every = above(opts.every or 1, 0, "every", "{every = 4}")
  local old = loops[name]
  local l = old or {n = 0}
  local offset = tonumber(opts.offset or 0)
  -- one that goes round differently from now on is still on the grid
  if l.next and (l.every ~= every or l.offset ~= offset) then
    l.next = math.ceil((l.next - offset) / every - 1e-9) * every + offset
  end
  l.fn, l.every, l.offset, l.source = fn, every, offset, __source()
  if not old then
    order[#order + 1] = name
    l.next = nil -- placed on the grid at the next tick
  end
  loops[name] = l
end

function own_seq.stop(name)
  if name == nil then
    loops, order = {}, {}
    return
  end
  if not loops[name] then
    __warn("There's no loop called " .. tostring(name) .. " to stop",
      #order > 0 and meant(name, order, "There's " .. __listed(order)) or "None are running")
  end
  loops[name] = nil
  for i, n in ipairs(order) do if n == name then table.remove(order, i); break end end
end

function own_seq.loops()
  local o = {}
  for _, n in ipairs(order) do o[#o + 1] = n end
  return o
end

-- every period of every loop that starts in [from, to)
function own_seq.__tick(from, to)
  for _, name in ipairs(own_seq.loops()) do
    local l = loops[name]
    if l then
      if l.next == nil or l.next < from - l.every then
        l.next = math.ceil((from - l.offset) / l.every - 1e-9) * l.every + l.offset
      end
      local function turn(fn, source)
        __begin(source)
        return caught(fn, __caught, setmetatable({start = l.next, pos = l.next, period = l.every, n = l.n, name = name}, Cursor))
      end
      local guard = 0
      -- (it may stop itself, or start again under its own name)
      while loops[name] == l and l.next < to and guard < 4096 do
        local so_far = __mark()
        local ok, err = turn(l.fn, l.source)
        if ok then
          l.good, l.good_source = l.fn, l.source
        else
          local before = l.good ~= l.fn and l.good or nil
          local endless = __tell(err, name, before ~= nil)
          -- keep playing the last good version
          if before then
            __rewind(so_far)
            l.fn, l.source = before, l.good_source
            turn(before, l.source)
          elseif endless then
            own_seq.stop(name)
            break
          end
        end
        l.n = l.n + 1
        l.next = l.next + l.every
        guard = guard + 1
      end
    end
  end
end

-- how the loops are now, to go back to if what comes next isn't to be kept
local held
function own_seq.__hold()
  held = {loops = {}, order = own_seq.loops()}
  for name, l in pairs(loops) do
    local was = {}
    for k, v in pairs(l) do was[k] = v end
    held.loops[name] = was
  end
end
function own_seq.__put_back()
  if not held then return end
  loops, order, held = held.loops, held.order, nil
  own_seq.__seek()
end

-- after a jump: every loop starts again from the next grid line at `beat`
function own_seq.__seek()
  for _, l in pairs(loops) do l.next = nil end
end

seq = module("seq", own_seq)

-- ---- patch: sounds -------------------------------------------------------------------------

local own_patch, Patch, Sound = {}, {}, {}
local params -- id -> {min, max, def, choices, log}, filled on first use

local function info()
  if not params then params = __params() end
  return params
end

local function a_patch(p, what, example)
  if type(p) ~= "table" or getmetatable(p) ~= Sound then
    __fail(what .. " comes from patch.load or patch.new, and this is " .. shown(p), "For example: " .. example)
  end
  return p
end

local function no_control(id)
  local near = __near(id, names_in(info(), ""))
  __fail("A synth has no control called " .. id, near and "Did you mean " .. near .. "?" or "patch.params() lists them all")
end

-- a value for a control, from a choice's name or a number, within what it goes to
local function fit(id, v)
  local p = info()[id]
  if type(v) == "string" and p.choices then
    for i, c in ipairs(p.choices) do
      if c:upper() == v:upper() then return i - 1 end
    end
    __fail(id .. " has no choice called " .. v, meant(v, p.choices, "There's " .. __listed(p.choices)))
  end
  if type(v) == "boolean" and p.choices and #p.choices == 2 then v = v and 1 or 0 end
  if not tonumber(v) then
    __fail(id .. (p.choices and " is one of its choices" or string.format(" goes from %g to %g", p.min, p.max))
      .. ", and this is " .. shown(v), p.choices and "There's " .. __listed(p.choices) or nil)
  end
  return math.max(p.min, math.min(p.max, number(v, id)))
end

-- controls whose names begin alike: p.f1, p.lfo[3]
local function group(values, prefix)
  local any = false
  for id in pairs(info()) do
    if id:sub(1, #prefix) == prefix and id:sub(#prefix + 1, #prefix + 1):match("[_%d]") then any = true; break end
  end
  if not any then no_control(prefix) end
  local function id_of(k) return prefix .. (type(k) == "number" and string.format("%d", k) or "_" .. tostring(k)) end
  return setmetatable({}, {
    __index = function(_, k)
      local id = id_of(k)
      if info()[id] then return rawget(values, id) or info()[id].def end
      return group(values, id)
    end,
    __newindex = function(_, k, v)
      local id = id_of(k)
      if not info()[id] then no_control(id) end
      rawset(values, id, fit(id, v))
    end,
  })
end

Sound.__index = function(self, k)
  if Patch[k] then return Patch[k] end
  local values = rawget(self, "__values")
  if info()[k] then return values[k] or info()[k].def end
  return group(values, tostring(k))
end
Sound.__newindex = function(self, k, v)
  if not info()[k] then no_control(tostring(k)) end
  rawget(self, "__values")[k] = fit(k, v)
end

local function make(base, values)
  return setmetatable({__base = base, __values = values or {}}, Sound)
end

function own_patch.new() return make(nil, {}) end

-- a factory patch by name
function own_patch.load(name)
  name = name_of(name, "A sound's name", 'patch.load("Reese")')
  local v, called = __factory(name)
  if not v then
    local all = __factory_names()
    local near = __near(name, all)
    __fail("There's no patch called " .. name, near and "Did you mean " .. shown(near) .. "?" or #all > 0 and "There's " .. __listed(all) or nil)
  end
  return make(called, v)
end

function own_patch.params() return names_in(info(), "") end

function Patch:values()
  local o = {}
  for k, v in pairs(rawget(self, "__values")) do o[k] = v end
  return o
end

function Patch:copy() return make(rawget(self, "__base"), self:values()) end

-- small random moves, each up to `amount` of the parameter's range (choices stay)
function Patch:mutate(amount, only)
  amount = number(amount, "How much to change", "p:mutate(0.1)")
  local q = self:copy()
  local v = rawget(q, "__values")
  for _, id in ipairs(own_patch.params()) do
    local p = info()[id]
    if not p.choices and (only == nil or id:find(only, 1, true) == 1) then
      local cur = v[id] or p.def
      local span = p.max - p.min
      v[id] = math.max(p.min, math.min(p.max, cur + (__rand() * 2 - 1) * amount * span))
    end
  end
  return q
end

methods("p", Patch, function(p) return type(p) == "table" and getmetatable(p) == Sound end)

-- a patch between two: numbers in between, choices from whichever is nearer
function own_patch.morph(a, b, t)
  local example = "patch.morph(p, q, 0.5)"
  a_patch(a, "The first sound", example)
  a_patch(b, "The second sound", example)
  t = number(t, "How far between them", example)
  local out = {}
  local va, vb = rawget(a, "__values"), rawget(b, "__values")
  for id, p in pairs(info()) do
    local x, y = va[id] or p.def, vb[id] or p.def
    -- one that's been put back to where it starts is said too: the sound it's made from may not have it there
    if va[id] or vb[id] then
      if p.choices then out[id] = (t < 0.5) and x or y
      else out[id] = math.max(p.min, math.min(p.max, x + (y - x) * t)) end
    end
  end
  return make(rawget(a, "__base"), out)
end

patch = module("patch", own_patch)

-- ---- host: the app -------------------------------------------------------------------------

local own_host, on_track, Track = {}, {}, {}
local readable = {name = true, kind = true, instrument = true, volume = true, pan = true, mute = true, solo = true, shift = true, group = true}
local settable = {"group", "instrument", "mute", "name", "pan", "patch", "shift", "solo", "volume"}

-- an instrument by its name, said if there isn't one
local function instrument(name)
  name = name_of(name, "A sound", '"Prism · Pluck" or "Kit"')
  local near = __instrument(name)
  if near then
    __warn("There's no sound called " .. name, near ~= "" and "Did you mean " .. shown(near) .. "?" or 'They\'re named as in Prismo: "Prism · Pluck" or "Kit"')
  end
  return name
end

-- the group that a track's to be in
local function group_for(name, group)
  if __kind(name) == "master" or name == "Master" then __fail("The Master can't be in a group") end
  group = track_there(group)
  local kind = __kind(group)
  if kind and kind ~= "group" then
    __fail(group .. " isn't a group", 'host.add("Band", "Group") adds one, and then any track can be in it')
  end
  local at, steps = group, 0
  while at and steps < 64 do
    if at == name then __fail(name .. " can't be in " .. group .. (at == group and ", as that's itself" or ", which is in it already")) end
    at, steps = __group(at), steps + 1
  end
  return group
end

Track.__index = function(self, k)
  if on_track[k] then return on_track[k] end
  if not readable[k] then
    if k == "patch" then __fail("A track's patch can be set, but not read", "host.track(name).instrument says what it plays with") end
    local all = names_in(on_track, "")
    for n in pairs(readable) do all[#all + 1] = n end
    table.sort(all)
    __fail("A track has nothing called " .. tostring(k), meant(k, all, "It has " .. __listed(all)))
  end
  local name = track_there(self)
  if k == "name" then return name end
  if k == "group" then return __group(name) end
  for _, t in ipairs(__tracks()) do
    if t.name == name then return t[k] end
  end
  return nil
end
Track.__newindex = function(self, k, v)
  local name = track_there(self)
  if k == "name" then
    v = name_of(v, "A track's name", 'host.track("Bass").name = "Low end"')
    if v == name or not __kind(name) then return end
    if __kind(name) == "master" or name == "Master" then __fail("The Master keeps its name") end
    if v == "" then __fail("A track's name can't be empty") end
    for _, n in ipairs(__track_names(false)) do
      if n == v then __fail("There's a track called " .. v .. " already", "Two with one name can't be told apart here") end
    end
    __call("rename", name, v)
    rawset(self, "__track", v)
    return
  elseif k == "patch" then
    a_patch(v, "A track's patch", 'host.track("Bass").patch = patch.load("Reese")')
    if __kind(name) then __call("patch", name, rawget(v, "__base"), v:values()) end
    return
  elseif k == "volume" or k == "pan" or k == "shift" then
    v = number(v, "A track's " .. k, 'host.track("Bass").' .. k .. " = " .. (k == "pan" and "0.3" or k == "shift" and "10" or "-6"))
  elseif k == "instrument" then
    v = instrument(v)
  elseif k == "group" then
    v = v ~= nil and group_for(name, v) or nil
  elseif k ~= "mute" and k ~= "solo" then
    __fail("A track has no " .. tostring(k) .. " to set", meant(k, settable, "It has " .. __listed(settable)))
  end
  if __kind(name) then __call(k, name, v) end
end

-- ---- what's in a track: its clips ----

local on_clip, Clip = {}, {}

-- notes from a script: steps over `length`, or a list, where each is {key, start, length, velocity} or has
-- those by name
local function notes_from(notes, length, example)
  if type(notes) == "string" then
    local list = {}
    local function go(steps, at, span)
      local step = span / #steps
      for i, x in ipairs(steps) do
        local s = at + (i - 1) * step
        if type(x) == "table" then go(x, s, step) elseif x then list[#list + 1] = {x, s, step * 0.9, 0.8} end
      end
    end
    go(pattern.parse(notes), 0, length)
    notes = list
  elseif notes ~= nil and type(notes) ~= "table" then
    __fail("A clip's notes are steps in quotes, or a list, and this is " .. shown(notes), "For example: " .. example)
  end
  local flat = {}
  for _, n in ipairs(notes or {}) do
    if type(n) ~= "table" then
      __fail("Each note in a clip is a list of its own, and this is " .. shown(n), 'For example: {{"c3", 0, 1}, {"e3", 1, 1}}')
    end
    local function part(v, what, otherwise) return v == nil and otherwise or number(v, what, '{"c3", 0, 1, 0.8}') end
    flat[#flat + 1] = {
      key = key(n[1] or n.key),
      start = part(n[2] or n.start, "Where a note starts", 0),
      len = part(n[3] or n.len, "How long a note is", 0.25),
      vel = math.max(0, math.min(1, part(n[4] or n.vel, "How hard a note's played", 0.8))),
      chance = math.max(0, math.min(1, part(n.chance, "The chance of a note", 1))),
      flam = n.flam and true or false,
      touch = n.touch,
    }
  end
  return flat
end

local function a_clip(id) return setmetatable({__clip = id}, Clip) end

-- a clip as it is now
local function clip_there(self)
  return __clip(rawget(self, "__clip")) or __fail("That clip isn't in the song any more")
end

local clip_has = {"kind", "length", "mute", "name", "notes", "remove", "start"}

Clip.__index = function(self, k)
  if on_clip[k] then return on_clip[k] end
  local c = clip_there(self)
  if k == "notes" then
    if c.kind == "recording" then __fail(c.name .. " is a recording, so it has no notes", "clip.kind says which it is") end
    return __notes(rawget(self, "__clip"))
  end
  if c[k] ~= nil and k ~= "track" then return c[k] end
  __fail("A clip has nothing called " .. tostring(k), meant(k, clip_has, "It has " .. __listed(clip_has)))
end
Clip.__newindex = function(self, k, v)
  local c, id = clip_there(self), rawget(self, "__clip")
  if k == "name" then
    __call("clip_name", id, name_of(v, "A clip's name", 'clip.name = "Verse"'))
  elseif k == "start" then
    v = number(v, "Where a clip starts", "clip.start = 16")
    if v < 0 then __fail("A clip can't start before the song does", "The song starts at 0") end
    __call("clip_start", id, v)
  elseif k == "mute" then
    __call("clip_mute", id, v)
  elseif k == "notes" then
    if c.kind == "recording" then __fail(c.name .. " is a recording, so it can't be given notes") end
    if v == nil then __fail("A clip's notes are a list, and this is nothing (nil)", "clip.notes = {} takes them all out") end
    __call("clip_notes", id, notes_from(v, c.length, 'clip.notes = "c3 ~ e3 g3"'))
  elseif k == "length" or k == "kind" then
    __fail("A clip's " .. k .. " can be read, but not set")
  else
    local can = {"mute", "name", "notes", "start"}
    __fail("A clip has no " .. tostring(k) .. " to set", meant(k, can, "It has " .. __listed(can)))
  end
end

function on_clip:remove()
  clip_there(self)
  __call("remove_clip", rawget(self, "__clip"))
end

methods("clip", on_clip, function(c) return type(c) == "table" and getmetatable(c) == Clip end)

-- a clip of notes: {{key, start, length, velocity}, ...} or a pattern string over `length`
function on_track:clip(start, length, notes, name)
  local example = 'track:clip(0, 4, "c3 ~ e3 g3")'
  local on = player(self)
  start = number(start, "Where a clip starts", example)
  length = above(length, 0, "How long a clip is", example)
  local flat = notes_from(notes, length, example)
  if __kind(on) == "instrument" then
    __call("clip", on, start, length, flat, name and tostring(name) or "", __new_id(on))
  end
  return self
end

function on_track:clips()
  local o = {}
  for i, id in ipairs(__clips(track_there(self))) do o[i] = a_clip(id) end
  return o
end

-- the clip with a name, or the one there is at a beat
function on_track:find(what)
  local name = track_there(self)
  local names = {}
  for _, id in ipairs(__clips(name)) do
    local c = __clip(id)
    if type(what) == "number" then
      if what >= c.start and what < c.start + c.length then return a_clip(id) end
      names[#names + 1] = string.format("%s (from %g to %g)", c.name, c.start, c.start + c.length)
    else
      if c.name == what then return a_clip(id) end
      names[#names + 1] = c.name
    end
  end
  if type(what) == "number" then
    __fail(string.format("%s has no clip at beat %g", name, what), #names > 0 and "There's " .. __listed(names) or name .. " has no clips yet")
  end
  what = name_of(what, "A clip's name", 'track:find("Verse")')
  local near = __near(what, names)
  __fail(name .. " has no clip called " .. what, #names == 0 and name .. " has no clips yet"
    or (near and "Did you mean " .. shown(near) .. "? " or "") .. "There's " .. __listed(names))
end

function on_track:remove()
  local name = track_there(self)
  if name == "Master" then __fail("The Master can't be removed") end
  if __kind(name) then __call("remove_track", name) end
end

function on_track:set(id, value)
  local name
  name, id = control(self, id)
  if type(value) == "string" and info()[id] and info()[id].choices then value = fit(id, value) end
  value = number(value, "What to set " .. id .. " to", 'track:set("f1_cutoff", 800)')
  if __kind(name) then __call("param", name, id, value) end
  return self
end

-- ---- and its effects ----

local on_effect, Effect = {}, {}
local effect_has = {name = true, kind = true, on = true, part = true, listens_to = true}

local function an_effect(id) return setmetatable({__effect = id}, Effect) end

-- an effect as it is now; nothing, if it was put on a track that isn't there (which has been said)
local function effect_there(self)
  local id = rawget(self, "__effect")
  if id == 0 then return nil end
  return __effect(id) or __fail("That effect isn't in the song any more"), id
end

-- what to turn a knob to, from a choice's name or a number, within what it goes to
local function turned(knob, k, v)
  local choices = knob.choices
  if choices then
    if type(v) == "boolean" and #choices == 2 then v = v and 1 or 0 end
    if type(v) == "string" then
      local at
      for i, c in ipairs(choices) do
        if c:lower() == v:lower() then at = i - 1 end
      end
      v = at or __fail(k .. " has no choice called " .. v, meant(v, choices, "There's " .. __listed(choices)))
    elseif type(v) ~= "number" then
      __fail(k .. " is one of its choices, and this is " .. shown(v), "There's " .. __listed(choices))
    end
    return math.max(0, math.min(#choices - 1, math.floor(number(v, k) + 0.5)))
  end
  if not tonumber(v) then
    __fail(string.format("%s goes from %g to %g, and this is %s", k, knob.min, knob.max, shown(v)))
  end
  return math.max(math.min(knob.min, knob.max), math.min(math.max(knob.min, knob.max), number(v, k)))
end

local function effect_kind(kind, example)
  kind = name_of(kind, "An effect", example)
  local near = __device(kind)
  if near then
    __fail("There's no effect called " .. kind, near ~= "" and "Did you mean " .. shown(near) .. "?" or "There's " .. __listed(__device_names()))
  end
  return kind
end

local function knob_there(e, id, k)
  local knob, near = __knob(id, tostring(k))
  if knob then return knob end
  local all = __knobs(id)
  -- track:device() used to give the track back, so older scripts go on to it from here
  if on_track[k] or readable[k] or k == "patch" then
    local on = "host.track(" .. shown(e.track) .. ")"
    __fail(k .. " belongs to the track, and this is its " .. e.name,
      "track:device(…) gives the effect now, not the track. Write it on the track, on a line of its own: "
        .. on .. (on_track[k] and ":" .. k .. "(…)" or "." .. k))
  end
  __fail(e.name .. " has no knob called " .. tostring(k),
    near and "Did you mean " .. near .. "?" or #all > 0 and "It has " .. __listed(all) or "It has no knobs")
end

Effect.__index = function(self, k)
  if on_effect[k] then return on_effect[k] end
  local e, id = effect_there(self)
  if not e then return nil end
  if effect_has[k] then return e[k] end
  local knob = knob_there(e, id, k)
  return knob.choices and knob.choices[math.floor(knob.value + 0.5) + 1] or knob.value
end

Effect.__newindex = function(self, k, v)
  local e, id = effect_there(self)
  if not e then return end
  if k == "on" then
    __call("effect_on", id, v)
  elseif k == "part" then
    if v ~= nil then
      v = number(v, "The part of a split", "effect.part = 2")
      if v < 1 or v > 255 or v ~= math.floor(v) then __fail("The parts of a split are 1, 2 and so on, and this is " .. shown(v)) end
    end
    __call("effect_part", id, v)
  elseif k == "listens_to" then
    __call("listens_to", id, v ~= nil and track_there(v) or nil)
  elseif k == "kind" or k == "name" then
    __fail("An effect's " .. k .. " can be read, but not set")
  else
    __call("knob", id, k, turned(knob_there(e, id, k), k, v))
  end
end

-- the names of its knobs
function on_effect:knobs()
  local e, id = effect_there(self)
  return e and __knobs(id) or {}
end

function on_effect:remove()
  local e, id = effect_there(self)
  if e then __call("remove_effect", id) end
end

-- another on the same track, so that they can be written in a row
function on_effect:device(kind)
  local e = effect_there(self)
  kind = effect_kind(kind, 'track:device("reverb")')
  if not e then return self end
  local id = __new_id(e.track)
  __call("device", e.track, kind, id)
  return an_effect(id)
end

-- ---- where a track's sound goes ----

-- a shared effect to send to, by its track
local function shared(to)
  to = track_there(to)
  local kind = __kind(to)
  if kind and kind ~= "return" then
    __fail(to .. " isn't a shared effect", 'host.add("Room", "Return"):device("reverb") adds one')
  end
  return to, kind
end

-- send some of it to a shared effect, this many dB of it, in place of what it sent there
function on_track:send(to, level, opts)
  local example = 'track:send("Room", -12)'
  local name = track_there(self)
  local there
  to, there = shared(to)
  level = math.max(-60, math.min(6, number(level, "How much to send", example)))
  if opts ~= nil and type(opts) ~= "table" then
    __fail("The options of track:send go in braces, and this is " .. shown(opts), "For example: {pre = true}")
  end
  for k in pairs(opts or {}) do
    if k ~= "pre" then __warn("track:send has no option called " .. tostring(k), "It has pre") end
  end
  local kind = __kind(name)
  if kind == "return" or kind == "master" then
    __fail(name .. " can't send to " .. to, "Instruments, recordings and groups can")
  end
  if kind and there then __call("send", name, to, level, opts and opts.pre) end
  return self
end

-- and stop
function on_track:unsend(to)
  local name = track_there(self)
  to = shared(to)
  for _, s in ipairs(__kind(name) and __sends(name) or {}) do
    if s.to == to then __call("unsend", name, to) end
  end
  return self
end

function on_track:sends()
  return __sends(track_there(self))
end

-- ---- lines: what a control does along the song ----

-- one of a track's own controls by name, and what fits it
local function track_control(name, c, example)
  c = name_of(c, "A control", example)
  local low = c:lower()
  if low == "volume" then return {what = low}, {min = -60, max = 6} end
  if low == "pan" then return {what = low}, {min = -1, max = 1} end
  local to = c:match("^[Ss]end to (.+)$")
  if to then
    for _, s in ipairs(__sends(name)) do
      if s.to == to then return {what = "send", name = to}, {min = -60, max = 6} end
    end
    __fail(name .. " doesn't send to " .. to, "track:send(" .. shown(to) .. ", -12) has it do that")
  end
  local near = __control(name, c)
  if near or __kind(name) ~= "instrument" then
    __fail(name .. " has no control called " .. c,
      near and near ~= "" and "Did you mean " .. near .. "?"
        or "It has volume, pan, \"send to …\" and what its sound has. An effect's knobs are the effect's: track:devices()[1]:automate(…)")
  end
  return {what = "sound", name = c}
end

local function called(c)
  return c.what == "send" and "send to " .. c.name or c.what == "motion" and "value" or c.name or c.what
end

-- a line's points, in order, each {beat, value, bend} or with those by name
local function points_from(points, knob, c, example)
  if type(points) ~= "table" then
    __fail("A line is a list of points, and this is " .. shown(points), "For example: " .. example .. ". {} takes it away")
  end
  local what, all = called(c), {}
  for i, p in ipairs(points) do
    if type(p) ~= "table" then
      __fail("Each point of a line is a list of its own, and this is " .. shown(p), "For example: " .. example)
    end
    local beat = number(p[1] or p.beat, "The beat of a point", example)
    if beat < 0 then __fail("A point can't be before the song starts", "The song starts at 0") end
    local v = p[2]
    if v == nil then v = p.value end
    if knob then
      v = turned(knob, what, v)
    else
      -- a synth's choices by name
      local has = info()[c.name]
      v = type(v) == "string" and has and has.choices and fit(c.name, v) or number(v, what, example)
    end
    local bend = p[3] or p.bend or 0
    all[i] = {beat = beat, value = v, bend = math.max(-1, math.min(1, number(bend, "How a line bends", "{0, -20, 0.5}"))), i = i}
  end
  if #all == 0 and next(points) ~= nil and points.on == nil then
    __fail("There are no points in this line", "For example: " .. example .. ". {} takes it away")
  end
  table.sort(all, function(a, b) return a.beat < b.beat or a.beat == b.beat and a.i < b.i end)
  return all, points.on ~= false
end

local function draw(track, c, knob, points, example)
  __call("automate", track, c, points_from(points, knob, c, example))
end

-- have a control follow a line along the song, in place of any it had
function on_track:automate(control, points)
  local example = 'track:automate("volume", {{0, -20}, {16, -6}})'
  local name = track_there(self)
  if not __kind(name) then return self end
  local c, range = track_control(name, control, example)
  draw(name, c, range, points, example)
  return self
end

-- a control's line, or nothing
function on_track:automation(control)
  local name = track_there(self)
  return __line(name, (track_control(name, control, 'track:automation("volume")')))
end

-- the controls that have one
function on_track:automated()
  local o = {}
  for _, c in ipairs(__lines(track_there(self))) do
    if c.what ~= "effect" and c.what ~= "motion" then o[#o + 1] = called(c) end
  end
  return o
end

function on_effect:automate(knob, points)
  local example = 'eq:automate("band_1_gain", {{0, -12}, {16, 0}})'
  local e, id = effect_there(self)
  knob = name_of(knob, "A knob", example)
  if e then draw(e.track, {what = "effect", of = id, name = knob}, knob_there(e, id, knob), points, example) end
  return self
end

-- (one with choices has them by name, as they're read)
function on_effect:automation(knob)
  local e, id = effect_there(self)
  knob = name_of(knob, "A knob", 'eq:automation("band_1_gain")')
  if not e then return nil end
  local choices = knob_there(e, id, knob).choices
  local line = __line(e.track, {what = "effect", of = id, name = knob})
  for _, p in ipairs(choices and line or {}) do p.value = choices[math.floor(p.value + 0.5) + 1] end
  return line
end

function on_effect:automated()
  local e, id = effect_there(self)
  local o = {}
  for _, k in ipairs(e and __knobs(id) or {}) do
    if __line(e.track, {what = "effect", of = id, name = k}) then o[#o + 1] = k end
  end
  return o
end

-- ---- motion: what moves controls over and over, or as notes play ----

local on_motion, Motion = {}, {}

local function a_motion(id) return setmetatable({__motion = id}, Motion) end

local function motion_there(self)
  local id = rawget(self, "__motion")
  if id == 0 then return nil end
  return __motion(id) or __fail("That motion isn't in the song any more"), id
end

-- what there is to set of one, by its kind
local own_settings = {follower = "follows", steps = "steps", shape = "shape"}
local function settings(m)
  local all = {"name", "on", own_settings[m.kind]}
  for _, k in ipairs(m.knobs) do all[#all + 1] = k end
  table.sort(all)
  return all
end

local function no_setting(m, k)
  local all = settings(m)
  __fail("Motion that's " .. shown(m.kind) .. " has no " .. tostring(k), meant(k, all, "It has " .. __listed(all)))
end

Motion.__index = function(self, k)
  if on_motion[k] then return on_motion[k] end
  local m, id = motion_there(self)
  if not m then return nil end
  if k == "kind" or k == "name" or k == "on" or k == own_settings[m.kind] then return m[k] end
  local knob = __motion_knob(id, tostring(k)) or no_setting(m, k)
  return knob.choices and knob.choices[math.floor(knob.value + 0.5) + 1] or knob.value
end

Motion.__newindex = function(self, k, v)
  local m, id = motion_there(self)
  if not m then return end
  if k == "on" then
    __call("motion_on", id, v)
  elseif k == "name" then
    __call("motion_name", id, name_of(v, "The name of some motion", 'motion.name = "Wobble"'))
  elseif k == "kind" then
    __fail("What kind some motion is can be read, but not set", 'track:motion("lfo") adds another')
  elseif k == "follows" and m.kind == "follower" then
    __call("motion_follows", id, v ~= nil and track_there(v) or nil)
  elseif k == "steps" and m.kind == "steps" then
    if type(v) ~= "table" or #v == 0 or #v > 32 then
      __fail("Steps are a list of 1 to 32 numbers, and this is " .. (type(v) == "table" and "one of " .. #v or shown(v)), "For example: {1, 0, -1, 0}")
    end
    local all = {}
    for i, x in ipairs(v) do all[i] = math.max(-1, math.min(1, number(x, "A step", "{1, 0, -1, 0}"))) end
    __call("motion_steps", id, all)
  elseif k == "shape" and m.kind == "shape" then
    local example = '"math.sin(x * 2 * math.pi)"'
    v = name_of(v, "A shape", example)
    local f, why = read("local x = ... return (" .. v .. "\n)", "=shape", "t")
    local ok, came = pcall(f or function() error(why, 0) end, 0.25)
    if not ok or type(came) ~= "number" then
      __fail("This shape doesn't come to a number: " .. v, "It's a sum of x, which goes from 0 to 1. For example: " .. example)
    end
    __call("motion_shape", id, v)
  else
    __call("motion_knob", id, k, turned(__motion_knob(id, tostring(k)) or no_setting(m, k), k, v))
  end
end

-- what it's to move: one of its track's controls, or an effect and its knob
local function movable(m, what, knob, example)
  if type(what) == "table" and getmetatable(what) == Effect then
    local e, id = effect_there(what)
    if not e then return nil end
    if e.track ~= m.track then
      __fail("Motion moves what's on its own track, and this " .. e.name .. " is on " .. e.track,
        "host.track(" .. shown(e.track) .. "):motion(" .. shown(m.kind) .. ") adds some there")
    end
    knob = name_of(knob, "A knob", 'motion:move(eq, "band_1_gain", 0.3)')
    knob_there(e, id, knob)
    return {what = "effect", of = id, name = knob}
  end
  return (track_control(m.track, what, example))
end

-- move a control this far each way, as a share of all it goes to. 0 lets it go
function on_motion:move(what, ...)
  local example = 'motion:move("f1_cutoff", 0.25)'
  local m = motion_there(self)
  local of_effect = type(what) == "table"
  local far = select(of_effect and 2 or 1, ...)
  far = number(far, "How far to move it", of_effect and 'motion:move(eq, "band_1_gain", 0.3)' or example)
  if far < -1 or far > 1 then
    __fail("How far motion moves something goes from -1 to 1, and this is " .. shown(far), "0.25 is a quarter of all that it turns")
  end
  local c = m and movable(m, what, (...), example)
  if c then __call("move", rawget(self, "__motion"), c, far) end
  return self
end

function on_motion:moved()
  local m = motion_there(self)
  local o = {}
  for i, c in ipairs(m and m.moves or {}) do
    o[i] = {control = called(c), effect = c.what == "effect" and an_effect(c.of) or nil, depth = c.far}
  end
  return o
end

-- a knob of one's own can follow a line, and the rest go by themselves
local function by_hand(m)
  if m.kind ~= "knob" then
    __fail("Only motion that's a knob can follow a line, and this is " .. shown(m.kind), 'track:motion("knob") adds one')
  end
end

function on_motion:automate(points)
  local example = "knob:automate({{0, 0}, {16, 1}})"
  local m, id = motion_there(self)
  if m then
    by_hand(m)
    draw(m.track, {what = "motion", of = id}, {min = 0, max = 1}, points, example)
  end
  return self
end

function on_motion:automation()
  local m, id = motion_there(self)
  if not m then return nil end
  by_hand(m)
  return __line(m.track, {what = "motion", of = id})
end

function on_motion:remove()
  local m, id = motion_there(self)
  if m then __call("remove_motion", id) end
end

methods("motion", on_motion, function(m) return type(m) == "table" and getmetatable(m) == Motion end)

function on_track:motion(kind, opts)
  local example = 'track:motion("lfo", {beats = 2})'
  local name = track_there(self)
  kind = name_of(kind, "A kind of motion", example):lower()
  local kinds, is = __motion_kinds(), false
  for _, k in ipairs(kinds) do is = is or k == kind end
  if not is then __fail("There's no motion called " .. kind, meant(kind, kinds, "There's " .. __listed(kinds))) end
  if opts ~= nil and type(opts) ~= "table" then
    __fail("The settings of some motion go in braces, and this is " .. shown(opts), "For example: " .. example)
  end
  if not __kind(name) then return a_motion(0) end
  local id = __new_id(name)
  __call("motion", name, kind, id)
  local m = a_motion(id)
  for k, v in pairs(opts or {}) do m[k] = v end
  return m
end

function on_track:motions()
  local o = {}
  for i, id in ipairs(__motions(track_there(self))) do o[i] = a_motion(id) end
  return o
end

methods("effect", on_effect, function(e) return type(e) == "table" and getmetatable(e) == Effect end)

function on_track:device(kind)
  local name = track_there(self)
  kind = effect_kind(kind, 'track:device("reverb")')
  if not __kind(name) then return an_effect(0) end
  local id = __new_id(name)
  __call("device", name, kind, id)
  return an_effect(id)
end

-- its effects, in order, or only those of a kind
function on_track:devices(kind)
  local name = track_there(self)
  if kind ~= nil then kind = effect_kind(kind, 'track:devices("eq4")') end
  local o = {}
  for _, id in ipairs(__effects(name)) do
    if kind == nil or __effect(id).kind == kind then o[#o + 1] = an_effect(id) end
  end
  return o
end

methods("track", on_track, function(t) return type(t) == "table" and getmetatable(t) == Track end)

function own_host.track(name)
  return setmetatable({__track = name_of(name, "A track", 'host.track("Bass")')}, Track)
end

function own_host.tracks()
  local o = {}
  for _, t in ipairs(__tracks()) do if t.kind ~= "master" then o[#o + 1] = t.name end end
  return o
end

-- a new track: "Prism · Glass pad", "Kit", "Sampler · Keys", or a patch
function own_host.add(name, sound)
  name = name_of(name, "A track's name", 'host.add("Lead", "Prism · Pluck")')
  if type(sound) == "table" then
    a_patch(sound, "A track's sound", 'host.add("Lead", "Prism · Pluck")')
    __call("add", name, "Prism · " .. (rawget(sound, "__base") or "Init"))
    __call("patch", name, rawget(sound, "__base"), sound:values())
  else
    sound = sound == nil and "Prism · Pluck" or sound
    if sound ~= "Audio" and sound ~= "Group" and sound ~= "Return" then sound = instrument(sound) end
    __call("add", name, sound)
  end
  return own_host.track(name)
end

function own_host.command(name) __call("command", name_of(name, "A command", 'host.command("Undo")')) end
function own_host.marker(name, beat)
  local example = 'host.marker("Drop", 16)'
  __call("marker", name_of(name, "A part's name", example), number(beat, "Where a part starts", example))
end
function own_host.remove_marker(name)
  __call("remove_marker", name_of(name, "A part's name", 'host.remove_marker("Drop")'))
end

-- the song as if it were new, and no loops going
function own_host.clear()
  own_seq.stop()
  __call("clear")
end
function own_host.tempo(bpm, from, opts) go_at("host.tempo", bpm, from, opts) end

-- the tempo the song begins with, and each change
function own_host.tempos()
  local o = {}
  for i, t in ipairs(__tempos()) do o[i] = {beat = math.tointeger(t.beat) or t.beat, bpm = math.tointeger(t.bpm) or t.bpm, smooth = t.smooth} end
  return o
end
function own_host.remove_tempo(beat)
  beat = a_beat(beat, "Where the tempo changes", "host.remove_tempo(32)")
  if beat == 0 then __fail("The song has to begin with some tempo", "Set another: host.tempo(120)") end
  local at = {}
  for _, t in ipairs(own_host.tempos()) do
    if math.abs(t.beat - beat) < 1e-6 then return __call("remove_tempo", beat) end
    if t.beat > 0 then at[#at + 1] = tostring(t.beat) end
  end
  __fail("The tempo doesn't change at beat " .. shown(beat), #at > 0 and "It does at " .. __listed(at) or "It's the same all through")
end

-- ---- what the keys are tuned to
local root_names = {[0] = "c", "c#", "d", "d#", "e", "f", "f#", "g", "g#", "a", "a#", "b"}
-- a step above the first: in cents, or how many times as fast, such as "3/2"
local function a_step(x)
  local over, under = (type(x) == "string" and x or ""):match("^%s*(%d+)%s*/%s*(%d+)%s*$")
  over, under = tonumber(over), tonumber(under)
  if over and over > 0 and under > 0 then return 1200 * math.log(over / under, 2) end
  return number(x, "A step of a tuning", 'host.tuning({"9/8", "5/4", "3/2", 1200})')
end
local function steps_of(list)
  local o = {}
  for i, x in ipairs(list) do o[i] = a_step(x) end
  if #o < 1 or #o > 127 then
    __fail("A tuning has from 1 to 127 steps, and this has " .. #o, 'Each in cents or as a ratio, and the octave last: {"9/8", "5/4", "3/2", 1200}')
  end
  if o[#o] <= 0 then
    __fail("The last step of a tuning is where it begins again, so it's above 0", "It's 1200 for an octave")
  end
  return o
end
local function tuning_called(name)
  local word, names = name:lower(), {"equal"}
  for _, t in ipairs(__tunings()) do
    -- (What's after the colon says what it's for.)
    local short = t.name:lower():match("^[^:,]+")
    if word == short or word == t.name:lower() then return t end
    names[#names + 1] = short
  end
  __fail("There's no tuning called " .. name, meant(word, names, "There's " .. __listed(names)))
end

-- one by name, or its steps, built up from a note. Or what it is now: nil is the usual, twelve equal steps.
function own_host.tuning(what, root)
  if what == nil then
    local t = __tuning()
    if t then t.root = root_names[t.root] end
    return t
  end
  local example = 'host.tuning("just", "g")'
  local t
  if type(what) == "table" then
    t = {name = name_of(what.name or "Of your own", "A tuning's name", example), cents = steps_of(what.cents or what)}
    if root == nil then root = what.root end
  elseif name_of(what, "A tuning", example):lower() == "equal" then
    return __call("tuning")
  else
    t = tuning_called(what)
  end
  root = name_of(root == nil and "c" or root, "The note a tuning's built up from", example)
  if not root:lower():match("^[a-g][#b]?$") then
    __fail(shown(root) .. " isn't a note to build a tuning up from", "It's a letter from a to g, with # or b if it needs one: " .. example)
  end
  t.root = key(root .. "3") % 12
  __call("tuning", t)
end

-- a bar, counted from 1
local function a_bar(n, example)
  n = number(n, "A bar", example)
  if n < 1 or n ~= math.floor(n) then __fail("Bars are counted 1, 2 and so on, and this is " .. shown(n), "For example: " .. example) end
  return math.floor(n)
end

-- how many beats are in a bar, from a bar on
function own_host.time_signature(signature, bar)
  local example = 'host.time_signature("6/8", 17)'
  local num, den = name_of(signature, "A time signature", example):match("^%s*(%d+)%s*/%s*(%d+)%s*$")
  num, den = tonumber(num), tonumber(den)
  if not num then __fail(shown(signature) .. " isn't a time signature", "For example: " .. example) end
  if num < 1 or num > 32 then __fail("A bar has from 1 to 32 beats, and this has " .. num) end
  if not (den == 1 or den == 2 or den == 4 or den == 8 or den == 16) then
    __fail("The second number of a time signature is 1, 2, 4, 8 or 16, and this is " .. den)
  end
  __call("meter", a_bar(bar == nil and 1 or bar, example), num, den)
end

-- the one the song begins with, and each change
function own_host.time_signatures()
  local o = {}
  for i, m in ipairs(__meters()) do o[i] = {bar = m.bar, signature = m.num .. "/" .. m.den} end
  return o
end

-- the beat that a bar starts on
function own_host.bar(n)
  n = a_bar(n, "host.bar(17)")
  local beat, at, long = 0, 1, 4
  for _, m in ipairs(__meters()) do
    if m.bar >= n then
      if m.bar == 1 then long = m.num * 4 / m.den end
      break
    end
    beat, at, long = beat + (m.bar - at) * long, m.bar, m.num * 4 / m.den
  end
  beat = beat + (n - at) * long
  return math.tointeger(beat) or beat
end
function own_host.play() __call("play") end
function own_host.stop() __call("stop") end
function own_host.has(what) return own_host[what] ~= nil end

host = module("host", own_host)

-- controllers: what a MIDI controller does, written in Wish
--   midi.cc(21, function(v) host.track("Bass").volume = -40 + v * 46 end)   -- v is 0..1
--   midi.note(function(key, vel, on) ... end)
--   midi.on(function(status, a, b) ... end)                                   -- everything
local own_midi = {__cc = {}, __notes = {}, __any = {}}
function own_midi.cc(n, fn, channel)
  local example = "midi.cc(21, function(v) … end)"
  n = number(n, "Which knob", example)
  table.insert(own_midi.__cc, {n = n, fn = func(fn, "What a knob does", example), ch = channel})
end
function own_midi.note(fn, channel)
  table.insert(own_midi.__notes, {fn = func(fn, "What a key does", "midi.note(function(note, vel, on) … end)"), ch = channel})
end
function own_midi.on(fn)
  table.insert(own_midi.__any, func(fn, "What to do with it", "midi.on(function(status, a, b) … end)"))
end
-- how they are now, to go back to
local held
function own_midi.__hold()
  held = {}
  for _, k in ipairs({"__cc", "__notes", "__any"}) do held[k] = {table.unpack(own_midi[k])} end
end
function own_midi.__put_back()
  for k, v in pairs(held or {}) do own_midi[k] = v end
  held = nil
end
function own_midi.clear() own_midi.__cc, own_midi.__notes, own_midi.__any = {}, {}, {} end
function own_midi.__dispatch(st, a, b)
  local kind, ch = st & 0xf0, (st & 0x0f) + 1
  -- one that goes wrong is said, and the others still hear
  local function hear(fn, ...)
    __begin()
    local ok, err = caught(fn, __caught, ...)
    if not ok then __tell(err) end
  end
  for _, f in ipairs(own_midi.__any) do hear(f, st, a, b) end
  if kind == 0xb0 then
    for _, h in ipairs(own_midi.__cc) do
      if h.n == a and (h.ch == nil or h.ch == ch) then hear(h.fn, b / 127, ch) end
    end
  elseif kind == 0x90 or kind == 0x80 then
    local on = kind == 0x90 and b > 0
    for _, h in ipairs(own_midi.__notes) do
      if h.ch == nil or h.ch == ch then hear(h.fn, a, b / 127, on, ch) end
    end
  end
end
midi = module("midi", own_midi)
