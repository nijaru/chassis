-- Invoked once per phase by verify.py in a disposable REAPER profile.
local r = reaper
local dir = debug.getinfo(1, 'S').source:sub(2):match('(.+)/[^/]+$')
local jobs = assert(io.open(dir .. '/jobs.txt'))
local phase = jobs:read('*l')
local report = assert(io.open(dir .. '/result.txt', 'w'))
report:setvbuf('no')
local case
local function quit(message)
  report:write(message, '\n')
  report:close()
  jobs:close()
  if r.GetPlayState() & 1 ~= 0 then r.OnStopButton() end
  r.Main_OnCommand(40004, 0) -- Quit this disposable instance.
end
local function checked(fn)
  return function()
    local ok, err = xpcall(fn, debug.traceback)
    if not ok then quit(err) end
  end
end
local next_job
local function complete()
  if r.GetPlayState() & 1 ~= 0 then r.OnStopButton() end
  r.defer(next_job)
end
local function add_fx(track, name, id)
  local fx = r.TrackFX_AddByName(track, 'CLAP: ' .. name, false, -1)
  assert(fx >= 0, 'REAPER did not instantiate ' .. name)
  local ok, ident = r.TrackFX_GetNamedConfigParm(track, fx, 'fx_ident')
  assert(ok and ident == id, 'Unexpected FX identity: ' .. ident)
  return fx
end
local function save(name)
  assert(r.GetSetProjectInfo_String(0, 'RENDER_PATTERN', name, true))
  r.Main_SaveProjectEx(0, dir .. '/' .. name .. '.rpp', 8)
end
local function clear_fades(item)
  for _, key in ipairs({'D_FADEINLEN', 'D_FADEOUTLEN', 'D_FADEINLEN_AUTO', 'D_FADEOUTLEN_AUTO'}) do
    assert(r.SetMediaItemInfo_Value(item, key, 0))
  end
end

local function verify_restart(track, item)
  local fx = add_fx(track, 'Chassis Delayed Probe', 'com.nijaru.chassis.delayed-probe')
  local guid = r.TrackFX_GetFXGUID(track, fx)
  assert(guid and guid ~= '')
  local control
  for i = 0, r.TrackFX_GetNumParams(track, fx) - 1 do
    local ok, name = r.TrackFX_GetParamName(track, fx, i)
    if ok and name == 'Long Delay' then control = i end
  end
  assert(control, 'REAPER did not enumerate Long Delay')
  local function config(key)
    local ok, value = r.TrackFX_GetNamedConfigParm(track, fx, key)
    assert(ok, 'REAPER did not expose ' .. key)
    return value
  end
  local states
  if case == 'restart-state' then
    local file = assert(io.open(dir .. '/delay-states.txt'))
    states = {assert(file:read('*l')), assert(file:read('*l'))}
    file:close()
  end

  assert(r.SetMediaItemInfo_Value(item, 'B_LOOPSRC', 1))
  assert(r.SetMediaItemInfo_Value(item, 'D_LENGTH', 10))
  assert(r.SetMediaTrackInfo_Value(track, 'I_PERFFLAGS', 2))
  local steps = {{64, 0}, {128, 1}, {64, 0}}
  local step, last_position = 1, 0
  local deadline
  local tick
  tick = checked(function()
    assert(r.GetPlayState() & 1 ~= 0, 'transport stopped during restart test')
    assert(r.TrackFX_GetFXGUID(track, fx) == guid, 'FX replaced during restart test')
    assert(r.TrackFX_GetEnabled(track, fx) and not r.TrackFX_GetOffline(track, fx),
      'FX disabled or taken offline')
    local position = r.GetPlayPositionEx(0)
    local expected, value = table.unpack(steps[step])
    local pdc = tonumber(config('pdc'))
    if r.time_precise() >= deadline then
      local accepted = states and (config('clap_chunk') == states[value + 1])
        or not states and (r.TrackFX_GetParamNormalized(track, fx, control) == value)
      error(string.format('%s: expected PDC %d, found %s; edit visible: %s',
        case, expected, tostring(pdc), tostring(accepted)))
    end
    if pdc == expected and position > last_position + 0.05 then
      assert(r.TrackFX_GetParamNormalized(track, fx, control) == (states and 0 or value),
        'unexpected Long Delay parameter')
      if states then
        assert(config('clap_chunk') == states[value + 1], 'unexpected saved CHSS after recall')
      end
      report:write(string.format('PDC %d at %.3fs, same enabled FX\n', pdc, position))
      step, last_position = step + 1, position
      if step > #steps then
        complete()
        return
      end
      local next_value = steps[step][2]
      if states then
        assert(r.TrackFX_SetNamedConfigParm(track, fx, 'clap_chunk', states[next_value + 1]))
      else
        assert(r.TrackFX_SetParamNormalized(track, fx, control, next_value))
      end
      deadline = r.time_precise() + 2
    end
    r.defer(tick)
  end)
  r.defer(checked(function()
    r.SetEditCurPos(0, false, false)
    r.OnPlayButton()
    deadline = r.time_precise() + 2
    r.defer(tick)
  end))
end

local function build()
  local rate = case == 'pdc96' and 96000 or 48000
  for key, value in pairs({PROJECT_SRATE=rate, PROJECT_SRATE_USE=1, RENDER_SRATE=rate,
    RENDER_CHANNELS=2, RENDER_SETTINGS=0, RENDER_BOUNDSFLAG=0, RENDER_STARTPOS=0,
    RENDER_ENDPOS=1, RENDER_TAILFLAG=0, RENDER_DITHER=0}) do
    r.GetSetProjectInfo(0, key, value, true)
  end
  assert(r.GetSetProjectInfo_String(0, 'RENDER_FILE', dir, true))
  assert(r.GetSetProjectInfo_String(0, 'RENDER_FORMAT', 'ZXZhdyAAAQ==', true)) -- IEEE float WAV
  assert(r.CountTracks(0) == 0, 'Expected an empty project')
  assert(r.InsertMedia(dir .. '/input' .. rate .. '.wav', 0) > 0, 'Input import failed')
  local track = assert(r.GetTrack(0, 0), 'Expected input track')
  assert(r.CountTracks(0) == 1 and r.CountTrackMediaItems(track) == 1)
  local item = r.GetTrackMediaItem(track, 0)
  clear_fades(item)
  if case == 'restart-dsp' or case == 'restart-state' then
    verify_restart(track, item)
    return
  end
  if case == 'dry' then save(case); complete(); return end

  if case == 'pdc48' or case == 'pdc96' then
    r.InsertTrackAtIndex(1, false)
    local wet = r.GetTrack(0, 1)
    local item = r.AddMediaItemToTrack(wet)
    local source = assert(r.PCM_Source_CreateFromFile(dir .. '/input' .. rate .. '.wav'))
    r.SetMediaItemTake_Source(r.AddTakeToMediaItem(item), source)
    assert(r.SetMediaItemInfo_Value(item, 'D_LENGTH', 1))
    clear_fades(item)
    local fx = add_fx(wet, 'Chassis Delayed Probe', 'com.nijaru.chassis.delayed-probe')
    save(case)
    assert(r.TrackFX_SetNamedConfigParm(wet, fx, 'chain_pdc_mode', '2')) -- Ignore PDC.
    save(case .. '-uncompensated')
    complete()
    return
  end

  local fx = add_fx(track, 'Chassis Conformance', 'com.nijaru.chassis.conformance')
  local trim
  for i = 0, r.TrackFX_GetNumParams(track, fx) - 1 do
    local ok, name = r.TrackFX_GetParamName(track, fx, i)
    if ok and name == 'Trim' then trim = i end
  end
  assert(trim, 'REAPER did not enumerate Trim')
  if case ~= 'preset' then
    local env = assert(r.GetFXEnvelope(track, fx, trim, true))
    r.DeleteEnvelopePointRange(env, -1, 2)
    for _, point in ipairs({{0, 0.25}, {0.5, 0.75}, {0.75, 0.5}}) do
      assert(r.InsertEnvelopePoint(env, point[1], point[2], 1, 0, false, true)) -- Square.
    end
    r.Envelope_SortPoints(env)
  end
  if case == 'automation' then save(case); complete(); return end

  r.SetMediaTrackInfo_Value(track, 'I_PERFFLAGS', 2) -- Disable anticipative FX for this track.
  local edited = false
  local deadline = r.time_precise() + 4
  local tick
  tick = checked(function()
    local position = r.GetPlayPositionEx(0)
    assert(r.time_precise() < deadline, 'Transport or Trim did not reach the active-save window')
    if r.GetPlayState() & 1 ~= 0 and position > 0.1 then
      if case == 'preset' and not edited then
        assert(r.TrackFX_SetParamNormalized(track, fx, trim, 0.25))
        edited = true
      end
      if position > 0.22 and position < 0.40 and r.TrackFX_GetParamNormalized(track, fx, trim) == 0.25 then
        report:write(string.format('Saved while playing at %.3fs with Trim 0.25\n', position))
        save(case)
        complete()
        return
      end
    end
    r.defer(tick)
  end)
  r.defer(checked(function()
    r.SetEditCurPos(0.05, false, false)
    r.OnPlayButton()
    r.defer(tick)
  end))
end

local function open_project(name)
  local _, current = r.EnumProjects(-1, '')
  assert((current == '' and r.IsProjectDirty(0) == 0) or current:sub(1, #dir + 1) == dir .. '/',
    'Refusing to replace a project outside the test directory')
  local path = dir .. '/' .. name .. '.rpp'
  r.Main_openProject('noprompt:' .. path)
  local _, loaded = r.EnumProjects(-1, '')
  assert(loaded == path, 'Failed to open ' .. path .. ', got ' .. loaded)
end

next_job = checked(function()
  local err
  case, err = jobs:read('*l')
  assert(not err, err)
  if not case then
    -- Live restart edits leave the last project dirty. Reload the disposable
    -- baseline instead of quitting with unsaved changes or altering save prefs.
    open_project('empty')
    r.defer(checked(function()
      assert(r.CountTracks(0) == 0 and r.IsProjectDirty(0) == 0,
        'Expected a clean temporary project before quitting')
      report:write('Clean project before quit\n')
      quit('OK')
    end))
    return
  end
  report:write(case, '\n')
  assert(r.GetPlayState() == 0, 'Previous project still playing')
  if phase == 'build' then
    open_project('empty')
    build()
  else
    open_project(case)
    r.Main_OnCommand(42230, 0) -- Render with saved settings, auto-close on completion.
    complete()
  end
end)

checked(function()
  assert(r.GetResourcePath() == dir .. '/profile', 'Not the isolated REAPER profile')
  assert(phase == 'build' or phase == 'render')
  report:write(r.GetAppVersion(), '\n')
  if phase == 'build' then
    assert(r.CountTracks(0) == 0, 'Expected an empty startup project')
    r.Main_SaveProjectEx(0, dir .. '/empty.rpp', 0)
  end
  r.defer(next_job)
end)()
