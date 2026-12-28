-- The part of Resolve's scripting API that "VOD2Clips Import.lua" uses, for test_resolve_script.py.
-- Records what the script builds in the global table CALLS.
CALLS = { timelines = {}, texts = {}, imported = {}, asked = 0, log = {}, keys = {}, items = {} }

function print(line) CALLS.log[#CALLS.log + 1] = line end

local function item(name, path)
  local it = {}
  function it:GetName() return name end
  function it:GetClipProperty(key) return key == "File Path" and path or "60" end
  return it
end

local function folder()
  local f = { clips = {}, subs = {} }
  function f:GetClipList() return self.clips end
  function f:GetSubFolderList() return self.subs end
  return f
end

-- A modifier's output, as far as the word highlight follows it (#40)
local function connected(tool)
  return { GetConnectedOutput = function() return { GetTool = function() return tool end } end }
end

local function spline()
  local s = {}
  function s:SaveSettings() return { Tools = { Spline = { KeyFrames = {} } } } end
  function s:LoadSettings(settings)
    CALLS.keys[#CALLS.keys + 1] = settings.Tools.Spline.KeyFrames
    return true
  end
  return s
end

local function title(start)
  local tool = {}
  function tool:AddModifier(input)
    local cls = { SetInput = function() end }
    function cls:AddModifier(name) self[name] = connected(spline()) end
    self[input] = connected(cls)
  end
  function tool:SetInput(key, value)
    if key == "StyledText" then CALLS.texts[#CALLS.texts + 1] = value end
  end
  local t = {}
  function t:GetStart() return start end
  function t:GetFusionCompByIndex()
    return { FindToolByID = function() return tool end }
  end
  return t
end

local root, current = folder(), nil
local mp = {}
function mp:GetRootFolder() return root end
function mp:SetCurrentFolder(f) current = f end
function mp:AddSubFolder(parent)
  local f = folder()
  parent.subs[#parent.subs + 1] = f
  return f
end
function mp:ImportFolderFromFile(path)
  local f = self:AddSubFolder(root)
  f.clips[1] = item("VOD2Clips Text", "")
  CALLS.template = path
end
function mp:ImportMedia(files)
  local out = {}
  for i, path in ipairs(files) do
    out[i] = item(path, path)
    current.clips[#current.clips + 1] = out[i]
    CALLS.imported[#CALLS.imported + 1] = path
  end
  return out
end
function mp:CreateEmptyTimeline(name)
  CALLS.timelines[#CALLS.timelines + 1] = name
  local tl, tracks = {}, { video = 1, audio = 1 }
  function tl:SetSetting() return true end
  function tl:GetSetting() return "60" end
  function tl:GetStartFrame() return 0 end
  function tl:GetTrackCount(kind) return tracks[kind] end
  function tl:AddTrack(kind) tracks[kind] = tracks[kind] + 1 end
  return tl
end
function mp:AppendToTimeline(infos)
  local out = {}
  for i, info in ipairs(infos) do
    out[i] = title(info.recordFrame)
    CALLS.items[#CALLS.items + 1] = info
  end
  return out
end

local project = {}
function project:GetMediaPool() return mp end
function project:SetSetting() return true end
function project:SetCurrentTimeline() return true end

resolve = {}
function resolve:GetProjectManager()
  return { GetCurrentProject = function() return project end }
end
fusion = {}
function fusion:RequestFile() CALLS.asked = CALLS.asked + 1 end
