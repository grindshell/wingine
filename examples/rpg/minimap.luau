-- A map of the level, a pixel to a cell, for the debug panel: the ground by its kind, what's solid
-- standing on it, and everyone on the level, the player in their color and creatures in red.
--
-- It's a texture made once for each level and written each frame it shows, as everyone moves:
-- the ground, worked out again only once a cell of the level changes, copied, with everyone
-- written over the copy. Making a texture each frame would cost far more.

local wg = require("@wingine")
local characters = require("./characters")
local world = require("./world")

local minimap = {}

-- A color, `#rrggbb`, as `buffer.writeu32` writes its bytes, which are little-endian: the
-- number `0xAABBGGRR`, opaque.
local function packed(hex: string): number
    local function byte(at: number): number
        return tonumber(hex:sub(at, at + 1), 16) or error(`{hex} isn't a color`)
    end
    return 0xff000000 + byte(6) * 0x10000 + byte(4) * 0x100 + byte(2)
end

-- Each kind of ground, brighter than it's drawn so the map reads at a glance.
local GROUND = {
    grass = packed("#3f6b3a"),
    flowers = packed("#6f8f3f"),
    path = packed("#8a6a44"),
    water = packed("#3a6aa8"),
    paving = packed("#6a6c78"),
}
-- Whatever solid stands on the ground, such as trees, houses and fences.
local SOLID = packed("#1c1f24")
local FOE = packed("#e04040")
local PERSON = packed("#f4f0e8")

type Map = {
    texture: Texture,
    sprite: Sprite,
    columns: number,
    rows: number,
    -- The ground's pixels, and the level's `revision` they were worked out at.
    ground: buffer,
    revision: number,
    -- What's written each frame: the ground with everyone on it.
    pixels: buffer,
}

-- Each level's map, made the first time it shows.
local maps: { [world.Level]: Map } = {}

local function map_of(level: world.Level): Map
    local map = maps[level]
    if not map then
        local columns, rows = level.map:grid_size()
        local texture = wg.graphics.new_texture(columns, rows)
        map = {
            texture = texture,
            sprite = texture:sprite(),
            columns = columns,
            rows = rows,
            ground = buffer.create(columns * rows * 4),
            revision = -1,
            pixels = buffer.create(columns * rows * 4),
        }
        maps[level] = map
    end
    return map
end

-- Works out the ground's pixels from the level's cells.
local function paint_ground(level: world.Level, map: Map)
    for _, cell in level.cells do
        local solid = cell.object ~= nil and level.map:is_solid(cell.column, cell.row)
        local color = if solid then SOLID else GROUND[cell.ground]
        buffer.writeu32(map.ground, (cell.row * map.columns + cell.column) * 4, color)
    end
    map.revision = level.revision
end

-- The color `character` shows in, `player` being the player.
local function color_of(character: characters.Character, player: characters.Character): number
    if character == player then
        return packed(character.tint)
    end
    return if character.foe then FOE else PERSON
end

-- The map of `level` as it is now, with `player` on it, and its size in pixels. It's written
-- again each time it's asked for, as the debug panel does each frame it shows.
function minimap.draw(level: world.Level, player: characters.Character): (Sprite, number, number)
    local map = map_of(level)
    if map.revision ~= level.revision then
        paint_ground(level, map)
    end
    buffer.copy(map.pixels, 0, map.ground)
    for _, character in level.characters do
        local column, row = character.mover:tile()
        if column >= 0 and column < map.columns and row >= 0 and row < map.rows then
            local color = color_of(character, player)
            buffer.writeu32(map.pixels, (row * map.columns + column) * 4, color)
        end
    end
    map.texture:write(map.pixels)
    return map.sprite, map.columns, map.rows
end

-- The color last written to cell `column`, `row` of `level`'s map, as `buffer.readu32` reads
-- it, or `nil` if the map hasn't shown yet: for tests.
function minimap.written(level: world.Level, column: number, row: number): number?
    local map = maps[level]
    return if map then buffer.readu32(map.pixels, (row * map.columns + column) * 4) else nil
end

return minimap
