-- Tools for trying the game out, which F1 shows and hides: a window of where the player is, with
-- a map of the level and who's on it (`minimap.luau`), their hit points and coins, the quest's
-- stage, their items and the color they're drawn in, and a bar
-- along the bottom of the canvas for jumping between maps, by its buttons or by Ctrl and the map's
-- number. They're laid out with egui, in the game's `gui`, over the game at the window's own
-- resolution. The bar is placed by the canvas's pixels (`ui:to_points`), so it keeps to the
-- canvas's bottom edge inside any bars round it, and the HUD keeps above it.

local wg = require("@wingine")
local battle = require("./battle")
local conf = require("./conf")
local dialogue = require("./dialogue")
local items = require("./items")
local minimap = require("./minimap")
local story = require("./story")
local world = require("./world")

local debug_panel = {}

-- How tall the bar along the bottom of the canvas is, in canvas pixels.
debug_panel.BAR = 24

-- How many points across each of the map's cells is.
local MAP_SCALE = 2

-- The keys that jump to each map with Ctrl, in the order the maps are listed, named as the game
-- names keys everywhere else: by where they are.
local JUMP_KEYS = { "Digit1", "Digit2", "Digit3", "Digit4" }
-- The same, named as presses name them: for what they type, as the key labelled 1 is "1" on any
-- layout.
local JUMPS = {}
for i, key in JUMP_KEYS do
    JUMPS[i] = wg.input.key_name(key)
end

-- The colors the player can be drawn in: their own first.
local COLORS = {
    { name = "Sand", color = "#f2d3ab" },
    { name = "Moss", color = "#9fc27a" },
    { name = "Sky", color = "#8fb8de" },
    { name = "Rose", color = "#e59aa8" },
}

-- Every kind of item, by name, in order.
local ITEMS = {}
for name in items.kinds do
    table.insert(ITEMS, name)
end
table.sort(ITEMS)

-- `name` with its first letter a capital.
local function capitalized(name: string): string
    return name:sub(1, 1):upper() .. name:sub(2)
end

-- Whether jumping away now would leave an event half done.
local function busy(): boolean
    return rpg.busy > 0 or battle.is_active() or dialogue.is_open()
end

-- Jumps to one of `maps` with `go_to` when Ctrl and its number are pressed. Called from `update`
-- while the panel shows.
function debug_panel.update(maps: { string }, go_to: (string) -> ())
    if busy() then
        return
    end
    for _, press in wg.input.key_presses() do
        local map = maps[table.find(JUMPS, press.key) or 0]
        if map and press.ctrl and not press.alt and not press.shift then
            go_to(map)
            return
        end
    end
end

-- The window of the player's state.
local function window(ui: Ui)
    ui:window({ title = "Debug", x = 12, y = 12, resizable = false }, function(ui)
        local player = rpg.player
        local level = rpg.level :: world.Level
        ui:horizontal(function(ui)
            ui:sprite(player.sprite, player.tint, 32, 32)
            local column, row = player.mover:tile()
            ui:label(`{level.title}, at {column}, {row}`)
        end)
        local map, columns, rows = minimap.draw(level, player)
        ui:sprite(map, nil, columns * MAP_SCALE, rows * MAP_SCALE)
        ui:separator()

        ui:hover("Up to the most the player's gear allows.", function(ui)
            rpg.hp = ui:slider("HP", rpg.hp, 1, items.stats().max_hp, 1)
        end)
        rpg.coins = math.floor(ui:drag("Coins", rpg.coins, 1, 0, 9999))
        ui:hover("Skipping ahead skips what happens on the way.", function(ui)
            rpg.quest = ui:combo("Quest", rpg.quest, story.STAGES)
        end)
        ui:small("Creatures roam from the next map entered, while hunting.")

        -- The player in each color, framed in the one they're in.
        ui:horizontal(function(ui)
            ui:label("Color")
            for _, choice in COLORS do
                local options = {
                    tint = choice.color,
                    selected = player.tint == choice.color,
                    width = 16,
                    height = 16,
                }
                if ui:sprite_button(player.sprite, choice.name, options) then
                    player.tint = choice.color
                end
            end
        end)

        ui:collapsing("Items", function(ui)
            ui:grid("items", function(ui)
                for _, name in ITEMS do
                    ui:label(items.kind(name).name)
                    ui:monospace(tostring(items.count(name)))
                    local given, _, held = ui:button("+", { hover = "Shift-click for ten." })
                    if given then
                        for _ = 1, (if held and held.shift then 10 else 1) do
                            items.give(name)
                        end
                    end
                    -- Gear the player is using stays.
                    ui:enabled(items.count(name) > 0 and not items.in_use(name), function(ui)
                        local taken, all = ui:button("−", { hover = "Right-click for all of them." })
                        local count = if all then items.count(name) elseif taken then 1 else 0
                        for _ = 1, count do
                            items.take(name)
                        end
                    end)
                    ui:end_row()
                end
            end)
        end)
    end)
end

-- The bar along the bottom of the canvas, by whose buttons `go_to` jumps to one of `maps`.
local function bar(ui: Ui, maps: { string }, go_to: (string) -> ())
    local width, height = conf.resolution.width, conf.resolution.height
    local left, top = ui:to_points(0, height - debug_panel.BAR)
    local right, bottom = ui:to_points(width, height)
    local area = { id = "jumps", x = left, y = top, width = right - left, height = bottom - top }
    ui:area(area, function(ui)
        ui:enabled(not busy(), function(ui)
            ui:horizontal(function(ui)
                ui:label("Go to")
                for i, map in maps do
                    local key = JUMPS[i]
                    if ui:button(capitalized(map), { hover = if key then `Ctrl+{key}` else nil }) then
                        go_to(map)
                    end
                end
            end)
        end)
    end)
end

-- The window and the bar, in which `go_to(map)` jumps to one of `maps`.
function debug_panel.gui(ui: Ui, maps: { string }, go_to: (string) -> ())
    window(ui)
    bar(ui, maps, go_to)
end

return debug_panel
