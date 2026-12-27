-- SPDX-License-Identifier: GPL-3.0-or-later
-- Reference renders of Serum 2 presets, for tools/serum_compare.py.
--
--   REAPER -nosplash -new tools/reaper/serum_reference.lua
--
-- Opens a track with Serum 2, its window floating. Load a preset with Serum's own MENU > Load
-- Preset (a host can't hand Serum a preset: the demo takes presets only from its browser), then
-- write the preset's name ("pluck daydream") into go.txt in the work folder ($PRISMO_REF, or
-- ~/serum-ref). The script renders it with the notes serum_compare plays for that name into
-- out/<name>.wav (48 kHz, 24 bit) and adds the name to done.txt. Repeat for each preset.
local dir = (os.getenv("PRISMO_REF") or (os.getenv("HOME") .. "/serum-ref")) .. "/"
for i = reaper.CountTracks(0) - 1, 0, -1 do reaper.DeleteTrack(reaper.GetTrack(0, i)) end
reaper.InsertTrackAtIndex(0, true)
local tr = reaper.GetTrack(0, 0)
local fx = reaper.TrackFX_AddByName(tr, "VST3:Serum 2", false, -1)
reaper.TrackFX_Show(tr, fx, 3)    -- floating window

local function render(name)
  local tr = reaper.GetTrack(0, 0)
  for i = reaper.CountTrackMediaItems(tr) - 1, 0, -1 do reaper.DeleteTrackMediaItem(tr, reaper.GetTrackMediaItem(tr, i)) end
  local pluck = name:find("pluck") or name:find("key")
  local chord = name:find("lead") and {64} or {57, 60, 64, 67}
  local plan = pluck and {{0.0, chord, 1.2}, {1.5, {55, 59, 62, 65}, 1.2}} or {{0.0, chord, 2.6}}
  local item = reaper.CreateNewMIDIItemInProj(tr, 0, 3.6, false)
  local take = reaper.GetActiveTake(item)
  for _, n in ipairs(plan) do
    local a = reaper.MIDI_GetPPQPosFromProjTime(take, n[1])
    local b = reaper.MIDI_GetPPQPosFromProjTime(take, n[1] + n[3])
    for _, key in ipairs(n[2]) do reaper.MIDI_InsertNote(take, false, false, a, b, 0, key, 102, true) end
  end
  reaper.MIDI_Sort(take)
  reaper.GetSetProjectInfo(0, "RENDER_SRATE", 48000, true)
  reaper.GetSetProjectInfo(0, "RENDER_CHANNELS", 2, true)
  reaper.GetSetProjectInfo(0, "RENDER_BOUNDSFLAG", 1, true)
  reaper.GetSetProjectInfo_String(0, "RENDER_FILE", dir .. "out/", true)
  reaper.GetSetProjectInfo_String(0, "RENDER_PATTERN", name, true)
  reaper.GetSetProjectInfo_String(0, "RENDER_FORMAT", "ZXZhdxgAAQ==", true)
  reaper.Main_OnCommand(42230, 0)
end

local function watch()
  local g = io.open(dir .. "go.txt")
  if g then
    local name = g:read("l") g:close() os.remove(dir .. "go.txt")
    if name and name ~= "" then
      render(name)
      local d = io.open(dir .. "done.txt", "a") d:write(name .. "\n") d:close()
    end
  end
  reaper.defer(watch)
end
os.execute("mkdir -p '" .. dir .. "out'")
watch()
