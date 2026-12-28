--[[
VOD2Clips Import (installed by the VOD2Clips app)
Legt fuer jeden Clip eine eigene Timeline (1080x1920) an:
  V1/A1  Video mit Original-Ton (Layout und Namens-Overlay schon drin)
  V2     Untertitel als Text+ (auf Wunsch mit hervorgehobenem Wort, #40)
  V3     Hook als Text+
  A2     Musik, A3/A4 Soundeffekte

Aussehen der Texte: Liegen im Media Pool Text+ mit den Namen "TikTok Untertitel" und "TikTok Hook",
kommen Schrift, Farbe, Umrandung und Kasten aus ihnen; das Skript setzt dann nur Text, Zeit und Hoehe.
Sonst holt es die Vorlage "VOD2Clips Text", die mit der App kommt, und setzt Schrift, Groesse und
Umrandung selbst.

Aufruf: Workspace > Scripts > VOD2Clips Import
Hat die App gerade einen Clip vorbereitet ("In DaVinci Resolve oeffnen"), wird er ohne Rueckfrage
importiert. Sonst fragt ein Dateidialog nach der index.lua im resolve-Ordner eines VODs.
Ausgaben und Fehler: Workspace > Console

Ab Resolve 21.1 (kostenlose Version) duerfen Skripte keine Dateien mehr lesen (#395). Deshalb
schreibt die App die Daten der Clips zusaetzlich zwischen die beiden READY-Zeilen unten.
]]

local OUTPUT_ROOT = [==[__OUTPUT_ROOT__]==]
local TEMPLATE_BIN = [==[__TEMPLATE_BIN__]==]
local HOOK_TEMPLATE = "TikTok Hook"
local SUB_TEMPLATE = "TikTok Untertitel"
local OWN_TEMPLATE = "VOD2Clips Text"

local READY = nil
-- READY BEGIN
-- READY END

-- Up to Resolve 21.0 scripts can read files; later versions take the functions away or make them
-- fail, so really open a file that comes with the app
local canRead = pcall(function()
  assert(dofile and os.remove)
  assert(io.open(TEMPLATE_BIN, "rb")):close()
end)

local function log(fmt, ...) print("[VOD2Clips] " .. string.format(fmt, ...)) end

local resolve = resolve or (Resolve and Resolve())
if not resolve then log("Diese Resolve-Version gibt dem Skript keinen Zugriff auf das Projekt."); return end
local fu = fu or fusion
local project = resolve:GetProjectManager():GetCurrentProject()
if not project then log("Kein Projekt geoeffnet. Ein Projekt oeffnen und das Skript erneut starten."); return end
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

-- Clip waehlen: den gerade von der App vorbereiteten (einmalig), sonst per Dateidialog.
-- Ohne Dateizugriff: die Clips, die die App zuletzt in dieses Skript geschrieben hat.
local latest = OUTPUT_ROOT .. "/resolve_latest.lua"  -- "/" works on Windows and macOS
local indexPath = canRead and exists(latest) and dofile(latest) or nil
local prepared = indexPath and exists(indexPath)
if canRead and not prepared then
  indexPath = nil
  if fu and fu.RequestFile then
    local sep = OUTPUT_ROOT:find("\\", 1, true) and "\\" or "/"
    local ok, chosen = pcall(function()
      return fu:RequestFile(OUTPUT_ROOT .. sep, "index.lua",
        { FReqS_Title = "index.lua im resolve-Ordner des VODs waehlen" })
    end)
    if ok then
      if not chosen then log("Abgebrochen."); return end
      indexPath = chosen
    end
  end
end
if not canRead and not READY then
  log("Kein Clip vorbereitet. In der App beim Clip \"In DaVinci Resolve oeffnen\" waehlen und das Skript")
  log("erneut starten.")
  return
end
if canRead and (not indexPath or not exists(indexPath)) then
  log("Kein Clip-Paket gefunden. In der App beim Clip \"In DaVinci Resolve oeffnen\" waehlen oder")
  log("eine index.lua aus dem resolve-Ordner eines VODs angeben. Ausgabeordner: %s", OUTPUT_ROOT)
  return
end
local index = canRead and dofile(indexPath) or READY
log("VOD %s: %d Clip(s)", index.vod, #index.clips)

-- A clip is its package folder, or the content of its clip.lua when it comes from READY
local function clipData(clip)
  if type(clip) == "table" then return clip end
  return dofile(clip .. "/clip.lua")
end

local root = mp:GetRootFolder()

-- An empty project takes the clips' frame rate, so titles and music line up frame by frame;
-- Resolve allows this only before the first media is imported.
if #list(root:GetClipList()) == 0 and #list(root:GetSubFolderList()) == 0 and index.clips[1] then
  local first = clipData(index.clips[1])
  project:SetSetting("timelineFrameRate", tostring(first.fps))
end

-- Vorlagen: die eigenen des Projekts, sonst die der App
local hookTpl = findTemplate(root, HOOK_TEMPLATE)
local subTpl = findTemplate(root, SUB_TEMPLATE)
local ownTpl = nil
if not hookTpl or not subTpl then
  ownTpl = findTemplate(root, OWN_TEMPLATE)
  if not ownTpl and (not canRead or exists(TEMPLATE_BIN)) then
    mp:SetCurrentFolder(root)
    mp:ImportFolderFromFile(TEMPLATE_BIN)
    ownTpl = findTemplate(root, OWN_TEMPLATE)
  end
  if not ownTpl then
    log("Keine Text-Vorlage: %s konnte nicht importiert werden.", TEMPLATE_BIN)
    log("Alternativ im Media Pool zwei Text+ \"%s\" und \"%s\" anlegen und das Skript erneut starten.",
        SUB_TEMPLATE, HOOK_TEMPLATE)
    return
  end
  hookTpl = hookTpl or ownTpl
  subTpl = subTpl or ownTpl
end

local bin = mp:AddSubFolder(root, "VOD2Clips " .. index.vod) or root

local function textTool(item)
  local comp = item:GetFusionCompByIndex(1)
  if not comp then return nil end
  return comp:FindToolByID("TextPlus") or list(comp:GetToolList(false, "TextPlus"))[1]
end

-- Look of the app's own template: white text with a black outline, like the rendered clips
local function applyStyle(tool, font, size)
  if font and font ~= "" then tool:SetInput("Font", font); tool:SetInput("Style", "Regular") end
  if size then tool:SetInput("Size", size) end
  tool:SetInput("Red1", 1); tool:SetInput("Green1", 1); tool:SetInput("Blue1", 1)
  tool:SetInput("Enabled2", 1)
  tool:SetInput("Red2", 0); tool:SetInput("Green2", 0); tool:SetInput("Blue2", 0)
  tool:SetInput("Thickness2", 0.08)
end

local function setText(item, text, y, style)
  local tool = textTool(item)
  if not tool then return false end
  if style then applyStyle(tool, style.font, style.size) end
  tool:SetInput("StyledText", text)
  if y then tool:SetInput("Center", { 0.5, y }) end
  return true
end

-- Colours the word being spoken (#40): one keyframe per word on the title's character level
-- styling. Only that word gets a colour, so the others keep the template's. Resolve ignores a
-- styling that is set directly, but takes it from the settings of the spline (measured in 21.0).
local function highlightWords(item, e, rgb, frameOf)
  local tool = textTool(item)
  tool:AddModifier("StyledText", "StyledTextCLS")
  local cls = tool.StyledText:GetConnectedOutput():GetTool()
  cls:SetInput("Text", e.text)
  cls:AddModifier("CharacterLevelStyling", "BezierSpline")
  local spline = cls.CharacterLevelStyling:GetConnectedOutput():GetTool()
  local keys = {}
  for i, w in ipairs(e.words) do
    local colours = {}
    for c = 1, 3 do  -- 2401 to 2403: red, green and blue of the first shading element, the text
      colours[c] = { 2400 + c, w.first, w.last, Index = 0, Value = rgb[c] }
    end
    keys[i == 1 and 0 or frameOf(w.at)] = {
      i - 1,
      Flags = { StepIn = true, LockedY = true },
      Value = { __ctor = "StyledText", Array = colours, Value = "" },
    }
  end
  local settings = spline:SaveSettings()
  for _, t in pairs(settings.Tools) do
    if type(t) == "table" then t.KeyFrames = keys end
  end
  spline:LoadSettings(settings)
end

local function importClip(clip)
  local C = clipData(clip)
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
  if not media(C.video) then log("%s: Video konnte nicht importiert werden: %s", C.name, C.video); return end

  local tl = mp:CreateEmptyTimeline(C.name)
  if not tl then
    log("%s: Eine Timeline mit diesem Namen gibt es schon. Sie umbenennen oder loeschen und erneut starten.", C.name)
    return
  end
  project:SetCurrentTimeline(tl)
  tl:SetSetting("useCustomSettings", "1")
  tl:SetSetting("timelineResolutionWidth", "1080")
  tl:SetSetting("timelineResolutionHeight", "1920")
  tl:SetSetting("timelineFrameRate", tostring(C.fps))
  local fps = tonumber(tl:GetSetting("timelineFrameRate")) or C.fps
  local start = tl:GetStartFrame()
  local function fr(sec) return math.floor(sec * fps + 0.5) end
  -- Source frames of a media pool item, which counts in its own frame rate
  local function srcFrames(item, sec)
    local rate = tonumber(item:GetClipProperty("FPS")) or fps
    return math.max(1, math.floor(sec * rate + 0.5))
  end

  while tl:GetTrackCount("video") < 3 do tl:AddTrack("video") end
  local audioTracks = 2 + math.min(#C.sfx, 2)
  while tl:GetTrackCount("audio") < audioTracks do tl:AddTrack("audio", "stereo") end

  -- endFrame is exclusive, for media as for titles (measured in Resolve 21): one frame less leaves
  -- a black frame at every cut
  local infos = {}
  if C.pieces then
    -- Jump cuts: each kept piece of the uncut video is its own item, so the cuts can be moved
    local rec = start
    for _, p in ipairs(C.pieces) do
      local a, b = fr(p[1]), fr(p[2])
      infos[#infos + 1] = { mediaPoolItem = media(C.video), startFrame = a, endFrame = b,
                            trackIndex = 1, recordFrame = rec }
      rec = rec + (b - a)
    end
  else
    infos[1] = { mediaPoolItem = media(C.video), startFrame = 0, endFrame = fr(C.video_duration),
                 trackIndex = 1, recordFrame = start }
  end
  if C.music and media(C.music.file) then
    local m = media(C.music.file)
    infos[#infos + 1] = { mediaPoolItem = m, startFrame = 0, endFrame = srcFrames(m, C.music.duration),
                          trackIndex = 2, recordFrame = start, mediaType = 2 }
  end
  for i, s in ipairs(C.sfx) do
    local m = media(s.file)
    if m then
      infos[#infos + 1] = { mediaPoolItem = m, startFrame = 0, endFrame = srcFrames(m, s.duration),
                            trackIndex = 3 + ((i - 1) % 2), recordFrame = start + fr(s.at), mediaType = 2 }
    end
  end
  mp:AppendToTimeline(infos)

  local look = C.style or {}
  local function addTexts(tpl, entries, track, withY, style)
    if #entries == 0 then return 0 end
    -- startFrame/endFrame count in the template's own frames (60 fps for the app's template) and
    -- endFrame is exclusive for titles (measured in Resolve 21); rounded down, so a title never
    -- runs into the next one
    local tfps = tonumber(tpl:GetClipProperty("FPS")) or fps
    local tinfos, byStart = {}, {}
    for _, e in ipairs(entries) do
      local s, len = start + fr(e.start), fr(e["end"]) - fr(e.start)
      len = math.max(1, math.floor(len * tfps / fps))
      tinfos[#tinfos + 1] = { mediaPoolItem = tpl, startFrame = 0, endFrame = len,
                              trackIndex = track, recordFrame = s }
      byStart[s] = e
    end
    local done = 0
    for i, item in ipairs(list(mp:AppendToTimeline(tinfos))) do
      local e = byStart[item:GetStart()] or entries[i]
      local y = withY and e and e.y or (style and style.y) or nil
      if e and setText(item, e.text, y, style) then
        done = done + 1
        if e.words and #e.words > 0 and look.highlight then
          -- A title's own frames count from 0 in the timeline's frame rate
          local ok, err = pcall(highlightWords, item, e, look.highlight,
            function(at) return fr(at) - fr(e.start) end)
          if not ok then log("%s: Wort nicht hervorgehoben: %s", C.name, tostring(err)) end
        end
      end
    end
    return done
  end

  local subs = addTexts(subTpl, C.subs, 2, false, subTpl == ownTpl and look.subs or nil)
  local hooks = addTexts(hookTpl, C.hook, 3, true, hookTpl == ownTpl and look.hook or nil)
  log("%s: Timeline angelegt, %d/%d Untertitel, %d Hook, %s Musik, %d Effekt(e)",
      C.name, subs, #C.subs, hooks, C.music and "mit" or "ohne", #C.sfx)
end

for i, clip in ipairs(index.clips) do
  local ok, err = pcall(importClip, clip)
  if not ok then log("Fehler bei Clip %d: %s", i, tostring(err)) end
end
if prepared then os.remove(latest) end  -- once: the next start asks again
log("Fertig.")
