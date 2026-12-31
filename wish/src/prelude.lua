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
    local out = {}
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
      __note(name, self.pos + (opts.at or 0), key(x), opts.vel or 0.8, opts.len or 0.25)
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
    for i, x in ipairs(list) do
      local at = start + (i - 1) * step
      if type(x) == "table" then go(x, at, step)
      elseif x then
        __note(name, at, key(x), opts.vel or 0.8, (opts.len or 0.9) * step)
      end
    end
  end
  go(pat, self.pos, opts.over or self.period)
  return self
end
-- a euclidean rhythm on one key across the period
function cursor:euclid(track, k, hits, steps, opts)
  local name = player(track)
  k = key(k)
  opts = options(opts, "t:euclid", {"rotate", "len", "vel", "over"})
  local p = pattern.euclid(hits, steps, opts.rotate)
  local step = (opts.over or self.period) / steps
  for i, on in ipairs(p) do
    if on then __note(name, self.pos + (i - 1) * step, k, opts.vel or 0.8, (opts.len or 0.5) * step) end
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

function own_seq.tempo(bpm) __call("tempo", above(bpm, 0, "The tempo", "seq.tempo(120)")) end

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
  l.fn, l.every, l.offset = fn, every, offset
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
      local function turn(fn)
        __begin()
        return caught(fn, __caught, setmetatable({start = l.next, pos = l.next, period = l.every, n = l.n, name = name}, Cursor))
      end
      local guard = 0
      -- (it may stop itself, or start again under its own name)
      while loops[name] == l and l.next < to and guard < 4096 do
        local so_far = __mark()
        local ok, err = turn(l.fn)
        if ok then
          l.good = l.fn
        else
          local before = l.good ~= l.fn and l.good or nil
          local endless = __tell(err, name, before ~= nil)
          -- keep playing the last good version
          if before then
            __rewind(so_far)
            l.fn = before
            turn(before)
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
local readable = {name = true, kind = true, instrument = true, volume = true, pan = true, mute = true, solo = true, shift = true}
local settable = {"instrument", "mute", "name", "pan", "patch", "shift", "solo", "volume"}

-- an instrument by its name, said if there isn't one
local function instrument(name)
  name = name_of(name, "A sound", '"Prism · Pluck" or "Kit"')
  local near = __instrument(name)
  if near then
    __warn("There's no sound called " .. name, near ~= "" and "Did you mean " .. shown(near) .. "?" or 'They\'re named as in Prismo: "Prism · Pluck" or "Kit"')
  end
  return name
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
    local knob = knob_there(e, id, k)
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
      v = math.floor(number(v, k) + 0.5)
      knob.min, knob.max = 0, #choices - 1
    elseif not tonumber(v) then
      __fail(string.format("%s goes from %g to %g, and this is %s", k, knob.min, knob.max, shown(v)))
    end
    v = number(v, k)
    __call("knob", id, k, math.max(math.min(knob.min, knob.max), math.min(math.max(knob.min, knob.max), v)))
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
function own_host.tempo(bpm) __call("tempo", above(bpm, 0, "The tempo", "host.tempo(120)")) end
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
