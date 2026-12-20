-- SPDX-License-Identifier: GPL-3.0-or-later
-- Copyright (C) 2026 River Gleichsner and the Prismo contributors
-- Wish's modules, in Lua over a few primitives the runtime provides (__note, __param, __call,
-- __log, __params, __factory, __tracks, __rand). Loaded once into every runtime.

local note_names = {c = 0, d = 2, e = 4, f = 5, g = 7, a = 9, b = 11}

-- A key from a number or a name: "c4" is 60, "a#3" 58, "eb2" 39.
function key(x)
  if type(x) == "number" then return math.floor(x) end
  if type(x) ~= "string" then error("a key is a number or a name like c4", 3) end
  local l, acc, oct = x:lower():match("^([a-g])([#b]?)(-?%d+)$")
  if not l then error("not a key: " .. x, 3) end
  local k = note_names[l] + (oct + 2) * 12 -- c3 = 60 (the Prismo/Ableton convention)
  if acc == "#" then k = k + 1 elseif acc == "b" then k = k - 1 end
  return k
end

print = function(...)
  local parts = {}
  for i = 1, select("#", ...) do parts[#parts + 1] = tostring((select(i, ...))) end
  __log(table.concat(parts, "  "))
end

local function track_name(x)
  if type(x) == "table" and x.__track then return x.__track end
  if type(x) == "string" then return x end
  error("play on a track: its name, or host.track(name)", 3)
end

-- ---- patterns ------------------------------------------------------------------------------

pattern = {}

-- k hits spread over n steps (Bjorklund), rotated by r
function pattern.euclid(k, n, r)
  local out, bucket = {}, 0
  for i = 1, n do
    bucket = bucket + k
    if bucket >= n then bucket = bucket - n; out[i] = true else out[i] = false end
  end
  -- start on a hit
  local first = 1
  for i = 1, n do if out[i] then first = i; break end end
  local rot = {}
  for i = 1, n do rot[i] = out[((i - 1 + first - 1 + (r or 0)) % n) + 1] end
  return rot
end

function pattern.rev(t)
  local o = {}
  for i = #t, 1, -1 do o[#o + 1] = t[i] end
  return o
end

function pattern.rotate(t, n)
  local o, len = {}, #t
  for i = 1, len do o[i] = t[((i - 1 + n) % len) + 1] end
  return o
end

-- "c4 e4 [g4 a4] ~ c5": a list of steps; a step is a key, false (a rest), or a list (a
-- group played within its step)
function pattern.parse(s)
  local pos = 1
  local function list(close)
    local out = {}
    while true do
      local _, e = s:find("^%s*", pos); pos = e + 1
      local c = s:sub(pos, pos)
      if c == "" then
        if close then error("a group isn't closed in: " .. s, 4) end
        return out
      elseif c == "]" then
        pos = pos + 1
        return out
      elseif c == "[" then
        pos = pos + 1
        out[#out + 1] = list(true)
      else
        local tok = s:match("^[^%s%[%]]+", pos)
        pos = pos + #tok
        if tok == "~" or tok == "." then out[#out + 1] = false
        else out[#out + 1] = key(tonumber(tok) or tok) end
      end
    end
  end
  return list(false)
end

-- ---- the cursor a loop is called with --------------------------------------------------------

local Cursor = {}
Cursor.__index = Cursor

function Cursor:wait(beats) self.pos = self.pos + beats; return self end
function Cursor:at(beat) self.pos = self.start + beat; return self end
function Cursor:play(track, k, opts)
  opts = opts or {}
  if type(k) == "table" then
    for _, x in ipairs(k) do self:play(track, x, opts) end
    return self
  end
  __note(track_name(track), self.pos + (opts.at or 0), key(k), opts.vel or 0.8, opts.len or 0.25)
  return self
end
function Cursor:set(track, id, value)
  __param(track_name(track), id, value, self.pos)
  return self
end
function Cursor:ramp(track, id, from, to, opts)
  opts = opts or {}
  local over, steps = opts.over or self.period, opts.steps or 16
  for i = 0, steps do
    __param(track_name(track), id, from + (to - from) * i / steps, self.pos + over * i / steps)
  end
  return self
end
function Cursor:chance(p) return __rand() < p end
function Cursor:rand(a, b)
  if a == nil then return __rand() end
  if b == nil then a, b = 0, a end
  return a + (b - a) * __rand()
end
function Cursor:pick(list) return list[math.floor(__rand() * #list) + 1] end
-- true on every nth time round (from the first)
function Cursor:every(n, offset) return (self.n - (offset or 0)) % n == 0 end
-- play a pattern (a string in the mini-notation, or a parsed list) across the loop's period
function Cursor:steps(track, pat, opts)
  if type(pat) == "string" then pat = pattern.parse(pat) end
  opts = opts or {}
  local function go(list, start, span)
    local step = span / #list
    for i, x in ipairs(list) do
      local at = start + (i - 1) * step
      if type(x) == "table" then go(x, at, step)
      elseif x then
        __note(track_name(track), at, x, opts.vel or 0.8, (opts.len or 0.9) * step)
      end
    end
  end
  go(pat, self.pos, opts.over or self.period)
  return self
end
-- a euclidean rhythm on one key across the period
function Cursor:euclid(track, k, hits, steps, opts)
  opts = opts or {}
  local p = pattern.euclid(hits, steps, opts.rotate)
  local step = (opts.over or self.period) / steps
  for i, on in ipairs(p) do
    if on then __note(track_name(track), self.pos + (i - 1) * step, key(k), opts.vel or 0.8, (opts.len or 0.5) * step) end
  end
  return self
end

-- ---- seq: time -----------------------------------------------------------------------------

seq = {__loops = {}, __order = {}}

function seq.tempo(bpm) __call("tempo", bpm) end

-- a named loop, called each period with a cursor; redefining it takes over at its next period
function seq.loop(name, opts, fn)
  if type(opts) == "function" then fn, opts = opts, {} end
  opts = opts or {}
  local old = seq.__loops[name]
  local l = old or {n = 0}
  l.fn, l.every, l.offset = fn, opts.every or 1, opts.offset or 0
  l.good = l.good or fn
  if not old then
    seq.__order[#seq.__order + 1] = name
    l.next = nil -- placed on the grid at the next tick
  end
  seq.__loops[name] = l
end

function seq.stop(name)
  if name == nil then
    seq.__loops, seq.__order = {}, {}
    return
  end
  seq.__loops[name] = nil
  for i, n in ipairs(seq.__order) do if n == name then table.remove(seq.__order, i); break end end
end

function seq.loops()
  local o = {}
  for _, n in ipairs(seq.__order) do o[#o + 1] = n end
  return o
end

-- every period of every loop that starts in [from, to)
function seq.__tick(from, to)
  for _, name in ipairs(seq.__order) do
    local l = seq.__loops[name]
    if l then
      if l.next == nil or l.next < from - l.every then
        l.next = math.ceil((from - l.offset) / l.every - 1e-9) * l.every + l.offset
      end
      local guard = 0
      while l.next < to and guard < 4096 do
        local t = setmetatable({start = l.next, pos = l.next, period = l.every, n = l.n, name = name}, Cursor)
        local ok, err = pcall(l.fn, t)
        if ok then
          l.good = l.fn
        else
          __log("loop " .. name .. ": " .. tostring(err))
          -- keep playing the last good version
          if l.good ~= l.fn then
            l.fn = l.good
            pcall(l.fn, setmetatable({start = l.next, pos = l.next, period = l.every, n = l.n, name = name}, Cursor))
          end
        end
        l.n = l.n + 1
        l.next = l.next + l.every
        guard = guard + 1
      end
    end
  end
end

-- after a jump: every loop starts again from the next grid line at `beat`
function seq.__seek(beat)
  for _, l in pairs(seq.__loops) do l.next = nil end
  seq.__from = beat
end

-- ---- patch: sounds -------------------------------------------------------------------------

patch = {}
local Patch = {}
local params -- id -> {min, max, def, choices, log}, filled on first use

local function info()
  if not params then params = __params() end
  return params
end

local function choice_index(p, v)
  if type(v) ~= "string" then return v end
  for i, c in ipairs(p.choices or {}) do
    if c:upper() == v:upper() then return i - 1 end
  end
  error("no choice " .. v, 4)
end

local function group(values, prefix)
  return setmetatable({}, {
    __index = function(_, k)
      local id = prefix .. (type(k) == "number" and tostring(k) or "_" .. k)
      if info()[id] then return rawget(values, id) or info()[id].def end
      return group(values, id)
    end,
    __newindex = function(_, k, v)
      local id = prefix .. "_" .. k
      local p = info()[id]
      if not p then error("no parameter " .. id, 2) end
      v = choice_index(p, v)
      rawset(values, id, math.max(p.min, math.min(p.max, v)))
    end,
  })
end

Patch.__index = function(self, k)
  if Patch[k] then return Patch[k] end
  local values = rawget(self, "__values")
  if info()[k] then return values[k] or info()[k].def end
  return group(values, k)
end
Patch.__newindex = function(self, k, v)
  local p = info()[k]
  if not p then error("no parameter " .. tostring(k), 2) end
  v = choice_index(p, v)
  rawget(self, "__values")[k] = math.max(p.min, math.min(p.max, v))
end

local function make(base, values)
  return setmetatable({__base = base, __values = values or {}}, Patch)
end

function patch.new() return make(nil, {}) end

-- a factory patch by name
function patch.load(name)
  local v = __factory(name)
  if not v then error("no patch called " .. name, 2) end
  return make(name, v)
end

function patch.params()
  local o = {}
  for id, _ in pairs(info()) do o[#o + 1] = id end
  table.sort(o)
  return o
end

function Patch:values()
  local o = {}
  for k, v in pairs(rawget(self, "__values")) do o[k] = v end
  return o
end

function Patch:copy() return make(rawget(self, "__base"), self:values()) end

-- small random moves, each up to `amount` of the parameter's range (choices stay)
function Patch:mutate(amount, only)
  local q = self:copy()
  local v = rawget(q, "__values")
  for id, p in pairs(info()) do
    if not p.choices and (only == nil or id:find(only, 1, true) == 1) then
      local cur = v[id] or p.def
      local span = p.max - p.min
      v[id] = math.max(p.min, math.min(p.max, cur + (__rand() * 2 - 1) * amount * span))
    end
  end
  return q
end

-- a patch between two: numbers in between, choices from whichever is nearer
function patch.morph(a, b, t)
  local out = {}
  local va, vb = rawget(a, "__values"), rawget(b, "__values")
  for id, p in pairs(info()) do
    local x, y = va[id] or p.def, vb[id] or p.def
    if x ~= p.def or y ~= p.def then
      if p.choices then out[id] = (t < 0.5) and x or y else out[id] = x + (y - x) * t end
    end
  end
  return make(rawget(a, "__base"), out)
end

-- ---- host: the app -------------------------------------------------------------------------

host = {}
local Track = {}
Track.__index = function(self, k)
  if Track[k] then return Track[k] end
  for _, t in ipairs(__tracks()) do
    if t.name == self.__track then return t[k] end
  end
  return nil
end
Track.__newindex = function(self, k, v)
  if k == "patch" then
    __call("patch", self.__track, rawget(v, "__base"), v:values())
  elseif k == "volume" or k == "pan" or k == "mute" or k == "solo" or k == "instrument" then
    __call(k, self.__track, v)
  else
    error("a track has no " .. tostring(k) .. " to set", 2)
  end
end

-- a clip of notes: {{key, start, length, velocity}, ...} or a pattern string over `length`
function Track:clip(start, length, notes, name)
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
  end
  local flat = {}
  for _, n in ipairs(notes or {}) do
    flat[#flat + 1] = {key(n[1] or n.key), n[2] or n.start or 0, n[3] or n.len or 0.25, n[4] or n.vel or 0.8}
  end
  __call("clip", self.__track, start, length, flat, name or "")
  return self
end

function Track:set(id, value) __call("param", self.__track, id, value) return self end
function Track:device(kind) __call("device", self.__track, kind) return self end

function host.track(name)
  return setmetatable({__track = name}, Track)
end

function host.tracks()
  local o = {}
  for _, t in ipairs(__tracks()) do o[#o + 1] = t.name end
  return o
end

-- a new track: "Prism · Glass pad", "Kit", "Sampler · Keys", or a patch
function host.add(name, instrument)
  if type(instrument) == "table" and instrument.__values then
    __call("add", name, "Prism · " .. (rawget(instrument, "__base") or "Init"))
    __call("patch", name, rawget(instrument, "__base"), instrument:values())
  else
    __call("add", name, instrument or "Prism · Pluck")
  end
  return host.track(name)
end

function host.command(name) __call("command", name) end
function host.marker(name, beat) __call("marker", name, beat) end
function host.tempo(bpm) __call("tempo", bpm) end
function host.play() __call("play") end
function host.stop() __call("stop") end
function host.has(what) return host[what] ~= nil end

-- controllers: what a MIDI controller does, written in Wish
--   midi.cc(21, function(v) host.track("Bass").volume = -40 + v * 46 end)   -- v is 0..1
--   midi.note(function(key, vel, on) ... end)
--   midi.on(function(status, a, b) ... end)                                   -- everything
midi = {__cc = {}, __notes = {}, __any = {}}
function midi.cc(n, fn, channel)
  table.insert(midi.__cc, {n = n, fn = fn, ch = channel})
end
function midi.note(fn, channel)
  table.insert(midi.__notes, {fn = fn, ch = channel})
end
function midi.on(fn) table.insert(midi.__any, fn) end
function midi.clear() midi.__cc, midi.__notes, midi.__any = {}, {}, {} end
function midi.__dispatch(st, a, b)
  local kind, ch = st & 0xf0, (st & 0x0f) + 1
  for _, f in ipairs(midi.__any) do f(st, a, b) end
  if kind == 0xb0 then
    for _, h in ipairs(midi.__cc) do
      if h.n == a and (h.ch == nil or h.ch == ch) then h.fn(b / 127, ch) end
    end
  elseif kind == 0x90 or kind == 0x80 then
    local on = kind == 0x90 and b > 0
    for _, h in ipairs(midi.__notes) do
      if h.ch == nil or h.ch == ch then h.fn(a, b / 127, on, ch) end
    end
  end
end
