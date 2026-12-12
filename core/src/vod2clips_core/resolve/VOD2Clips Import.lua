--[[
VOD2Clips Import (installed by the VOD2Clips app; based on "TikTok Clips importieren")
Legt fuer jeden Clip eines VODs eine eigene Timeline (1080x1920) an:
  V1/A1  Video mit Original-Ton (Layout und Namens-Overlay schon drin)
  V2     Untertitel als Text+ (Vorlage "TikTok Untertitel")
  V3     Hook als Text+ (Vorlage "TikTok Hook")
  A2     Musik, A3/A4 Soundeffekte

Einmalig vorbereiten: im Media Pool des Projekts zwei Text+ anlegen und so benennen:
  "TikTok Untertitel" und "TikTok Hook"
(Text+ auf die Timeline ziehen, gestalten, in den Media Pool ziehen, umbenennen.)
Schrift, Farbe, Umrandung und Kasten kommen aus diesen Vorlagen. Das Skript setzt nur Text, Zeit und Hoehe.

Aufruf: Workspace > Scripts > TikTok Clips importieren
Ausgaben und Fehler: Workspace > Console
]]

local OUTPUT_ROOT = [==[__OUTPUT_ROOT__]==]
local HOOK_TEMPLATE = "TikTok Hook"
local SUB_TEMPLATE = "TikTok Untertitel"

local function log(fmt, ...) print("[TikTok] " .. string.format(fmt, ...)) end

local resolve = resolve or Resolve()
local fu = fu or fusion
local project = resolve:GetProjectManager():GetCurrentProject()
if not project then log("Kein Projekt geoeffnet."); return end
local mp = project:GetMediaPool()

local function list(t)
  -- Resolve liefert Listen als Tabellen mit Zahlenschluesseln (teils 1.0, 2.0 ...) und haengt
  -- interne Eintraege wie "__flags" an. Nur die echten Listeneintraege in ihrer Reihenfolge behalten.
  local out = {}
  if type(t) ~= "table" then return out end
  local keys = {}
  for k, v in pairs(t) do
    if type(k) == "number" and type(v) ~= "number" and type(v) ~= "string" then keys[#keys + 1] = k end
  end
  table.sort(keys)
  for _, k in ipairs(keys) do out[#out + 1] = t[k] end
  return out
end

local function exists(path)
  local f = io.open(path, "r")
  if f then f:close(); return true end
  return false
end

local function findTemplate(folder, name)
  for _, clip in ipairs(list(folder:GetClipList())) do
    if string.lower(clip:GetName() or "") == string.lower(name) then return clip end
  end
  for _, sub in ipairs(list(folder:GetSubFolderList())) do
    local found = findTemplate(sub, name)
    if found then return found end
  end
  return nil
end

-- VOD auswaehlen: Dateidialog fuer index.lua, sonst das zuletzt erzeugte VOD
local latest = OUTPUT_ROOT .. "/resolve_latest.lua"  -- "/" works on Windows and macOS
local indexPath = exists(latest) and dofile(latest) or nil
if fu and fu.RequestFile then
  local ok, chosen = pcall(function()
    return fu:RequestFile(indexPath or (OUTPUT_ROOT .. "\\"), "index.lua",
      { FReqS_Title = "index.lua im resolve-Ordner des VODs waehlen" })
  end)
  if ok then
    if not chosen then log("Abgebrochen."); return end
    indexPath = chosen
  end
end
if not indexPath or not exists(indexPath) then
  log("Kein Clip-Paket gefunden. Erwartet: %s", latest); return
end
local index = dofile(indexPath)
log("VOD %s: %d Clip(s)", index.vod, #index.clips)

local root = mp:GetRootFolder()
local hookTpl = findTemplate(root, HOOK_TEMPLATE)
local subTpl = findTemplate(root, SUB_TEMPLATE)
if not hookTpl or not subTpl then
  log("Vorlage fehlt im Media Pool: %s%s", hookTpl and "" or ('"' .. HOOK_TEMPLATE .. '" '),
      subTpl and "" or ('"' .. SUB_TEMPLATE .. '"'))
  log("Text+ anlegen, in den Media Pool ziehen und genau so benennen. Danach Skript erneut starten.")
  return
end

local bin = mp:AddSubFolder(root, "TikTok " .. index.vod) or root

local function setText(item, text, y)
  local comp = item:GetFusionCompByIndex(1)
  if not comp then return false end
  local tool = comp:FindToolByID("TextPlus")
  if not tool then tool = list(comp:GetToolList(false, "TextPlus"))[1] end
  if not tool then return false end
  tool:SetInput("StyledText", text)
  if y then tool:SetInput("Center", { 0.5, y }) end
  return true
end

local function importClip(pkgPath)
  local C = dofile(pkgPath .. "/clip.lua")
  mp:SetCurrentFolder(bin)
  local files = { C.video }
  if C.music then files[#files + 1] = C.music.file end
  for _, s in ipairs(C.sfx) do files[#files + 1] = s.file end
  local byPath = {}
  local function remember(it) byPath[string.lower(it:GetClipProperty("File Path") or "")] = it end
  for _, it in ipairs(list(mp:ImportMedia(files))) do remember(it) end
  for _, it in ipairs(list(bin:GetClipList())) do  -- bei erneutem Import liegen die Dateien schon im Bin
    if not byPath[string.lower(it:GetClipProperty("File Path") or "")] then remember(it) end
  end
  local function media(path) return byPath[string.lower(path)] end
  if not media(C.video) then log("%s: Video konnte nicht importiert werden", C.name); return end

  local tl = mp:CreateEmptyTimeline(C.name)
  if not tl then log("%s: Timeline existiert schon oder konnte nicht angelegt werden", C.name); return end
  project:SetCurrentTimeline(tl)
  tl:SetSetting("useCustomSettings", "1")
  tl:SetSetting("timelineResolutionWidth", "1080")
  tl:SetSetting("timelineResolutionHeight", "1920")
  tl:SetSetting("timelineFrameRate", tostring(C.fps))
  local fps = tonumber(tl:GetSetting("timelineFrameRate")) or C.fps
  local start = tl:GetStartFrame()
  local function fr(sec) return math.floor(sec * fps + 0.5) end

  while tl:GetTrackCount("video") < 3 do tl:AddTrack("video") end
  local audioTracks = 2 + math.min(#C.sfx, 2)
  while tl:GetTrackCount("audio") < audioTracks do tl:AddTrack("audio", "stereo") end

  local infos = {}
  if C.pieces then
    -- Jump cuts: each kept piece of the uncut video is its own item, so the cuts can be moved
    local rec = start
    for _, p in ipairs(C.pieces) do
      local a, b = fr(p[1]), fr(p[2])
      infos[#infos + 1] = { mediaPoolItem = media(C.video), startFrame = a, endFrame = b - 1,
                            trackIndex = 1, recordFrame = rec }
      rec = rec + (b - a)
    end
  else
    infos[1] = { mediaPoolItem = media(C.video), startFrame = 0, endFrame = fr(C.video_duration) - 1,
                 trackIndex = 1, recordFrame = start }
  end
  if C.music and media(C.music.file) then
    infos[#infos + 1] = { mediaPoolItem = media(C.music.file), startFrame = 0,
                          endFrame = fr(C.music.duration) - 1, trackIndex = 2, recordFrame = start, mediaType = 2 }
  end
  for i, s in ipairs(C.sfx) do
    local m = media(s.file)
    if m then
      infos[#infos + 1] = { mediaPoolItem = m, startFrame = 0, endFrame = math.max(1, fr(s.duration)) - 1,
                            trackIndex = 3 + ((i - 1) % 2), recordFrame = start + fr(s.at), mediaType = 2 }
    end
  end
  mp:AppendToTimeline(infos)

  local function addTexts(tpl, entries, track, withY)
    if #entries == 0 then return 0 end
    local tinfos, byStart = {}, {}
    for _, e in ipairs(entries) do
      local s, len = start + fr(e.start), math.max(1, fr(e["end"]) - fr(e.start))
      tinfos[#tinfos + 1] = { mediaPoolItem = tpl, startFrame = 0, endFrame = len - 1,
                              trackIndex = track, recordFrame = s }
      byStart[s] = e
    end
    local done = 0
    for i, item in ipairs(list(mp:AppendToTimeline(tinfos))) do
      local e = byStart[item:GetStart()] or entries[i]
      if e and setText(item, e.text, withY and e.y or nil) then done = done + 1 end
    end
    return done
  end

  local subs = addTexts(subTpl, C.subs, 2, false)
  local hooks = addTexts(hookTpl, C.hook, 3, true)
  log("%s: Timeline angelegt, %d/%d Untertitel, %d Hook, %s Musik, %d Effekt(e)",
      C.name, subs, #C.subs, hooks, C.music and "mit" or "ohne", #C.sfx)
end

for _, pkg in ipairs(index.clips) do
  local ok, err = pcall(importClip, pkg)
  if not ok then log("Fehler bei %s: %s", pkg, tostring(err)) end
end
log("Fertig.")
