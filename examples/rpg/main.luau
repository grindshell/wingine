-- A top-down RPG, written entirely in Luau. Walk with the arrow keys or WASD; holding a direction
-- keeps walking. Press Space, Enter or E to examine whatever is in front of you, or to talk, and
-- Tab or I to open your bag. Escape or Backspace backs out of menus. Those are the defaults: the
-- title screen's Controls chooses others, as `controls.luau` describes. F1 shows tools for trying
-- the game out, in `debug_panel.luau`: a window of the player's state, and a bar for jumping
-- between maps, which Ctrl and a map's number do too.
--
-- The elder of Mossbrook asks you to check on the Stone Shrine, on the hill north of the
-- village. What you find there sets creatures loose on the hill, and you fight them one on one,
-- turn by turn, when they catch you. Beaten, you wake up back in the village; the village well
-- restores you. Coins from battles, and from poking around, buy gear at the village shop.
--
-- The world is in `world.luau`, its maps are scenes in `maps/` over the tiles of
-- `world.tileset.luau`, the people are in `characters.luau`, the
-- dialogue box in `dialogue.luau`, and conversations and events in `story.luau`. Battles are in
-- `battle.luau`, against the creatures in `foes.luau`. What the player carries is in
-- `items.luau`, the shop in `shop.luau`, and the bag in `bag.luau`. The game opens on the title
-- screen in `title.luau`, and saves itself after every event, as `progress.luau` describes. The
-- game's state is in the global table `rpg`, where tests can see it.
--
-- Run with `cargo run -- examples/rpg`. The tileset is Kenney's 1-bit Pack
-- (<https://kenney.nl/assets/1-bit-pack>, CC0). Its sprites are white on transparent, so they're
-- tinted when drawn. `strides.png` is a copy with its people and creatures mid-stride, for
-- walking.

local wg = require("@wingine")
local bag = require("./bag")
local battle = require("./battle")
local characters = require("./characters")
local controls = require("./controls")
local debug_panel = require("./debug_panel")
local dialogue = require("./dialogue")
local items = require("./items")
local minimap = require("./minimap")
local progress = require("./progress")
local story = require("./story")
local title = require("./title")
local conf = require("./conf")
local world = require("./world")

-- Each map's scene.
local MAPS = {
    village = "maps/village.scene.luau",
    shrine = "maps/shrine.scene.luau",
}

local WIDTH = conf.resolution.width
local HEIGHT = conf.resolution.height
local TILE = world.TILE

-- Where the game begins, and where the player wakes up after losing a battle: beside the elder.
local START = { map = "village", at = { 20, 13 }, facing = "up" }
local REVIVE = { map = "village", at = { 16, 8 }, facing = "up" }
-- Where the debug panel puts the player on each map, in the order it lists them: where the game
-- begins, and where the path from the village arrives on the shrine's map.
local ARRIVALS = { START, { map = "shrine", at = { 12, 18 }, facing = "up" } }
-- The player's stats, which they start the game with at full health.
local STATS = { max_hp = 36, attack = 6, defense = 4, speed = 5 }
-- Seconds a creature shows it's noticed the player before a battle starts.
local ALERT_SECONDS = 0.5
-- Seconds a creature leaves the player be after they get away from it.
local CALM_SECONDS = 3
-- Seconds the player takes to walk one tile.
local STEP_TIME = 0.16
-- Seconds between thuds while walking into something.
local BUMP_SECONDS = 0.3
-- Seconds the screen takes to fade out, and back in, between maps.
local FADE_SECONDS = 0.25
-- Seconds a map's name shows on arriving, and spends fading in and out.
local BANNER_SECONDS = 2.5
local BANNER_FADE = 0.5
local MUSIC_VOLUME = 0.5
-- Seconds music takes to crossfade between maps.
local MUSIC_FADE = 1
-- Movement actions, which are also the directions they walk in, checked in this order.
local DIRECTIONS = { "up", "down", "left", "right" }
-- What to do next, at each stage of the quest.
local OBJECTIVES = {
    start = "Talk to Elder Rowan.",
    accepted = "Check on the shrine, north of the village.",
    seen_shrine = "Tell Elder Rowan what you found.",
    hunt = "Drive the creatures off Shrine Hill.",
    cleared = "Tell Elder Rowan the shrine is safe.",
    done = "To be continued…",
}
-- The stage of the quest from which the player's hit points and coins show.
local SHOW_STATS = "hunt"
-- The title screen's choices.
local CONTINUE = "Continue"
local NEW_GAME = "New Game"
local CONTROLS = "Controls"

local BACKGROUND = "#101418"
local HERO = "#f2d3ab"
local HUD_PANEL = { r = 0, g = 0, b = 0, a = 0.6 }
-- What the screen fades to between maps.
local SHADE = "#000000"
local TEXT = "#f4f0e8"
local ALERT = "#f2c14e"

-- The actions, bound as the player chose, or to their defaults.
controls.load()

local bump = wg.audio.load("sounds/bump.wav")
local blip = wg.audio.load("sounds/blip.wav")
local chime = wg.audio.load("sounds/chime.wav")
wg.audio.set_music_volume(MUSIC_VOLUME)

local font = wg.graphics.default_font()

-- Everything that changes as the game plays. It's global so that tests can see it.
rpg = {
    -- Every level the player has been to, by name, so what changes on them lasts.
    levels = {} :: { [string]: world.Level },
    -- The level the player is on.
    level = nil :: world.Level?,
    player = characters.new({
        name = "you",
        sprite = world.sprite(27, 0),
        stride = world.stride(27, 0),
        tint = HERO,
        tile = START.at,
        step_time = STEP_TIME,
    }),
    -- How far the quest has got: see `story.luau`.
    quest = "start",
    -- The player's stats in battle, before their gear's bonuses, and their hit points, which
    -- last from battle to battle.
    stats = STATS,
    hp = STATS.max_hp,
    -- How many of each item the player carries, and the gear they've equipped in each slot, by
    -- name: see `items.luau`.
    items = {} :: { [string]: number },
    equipped = {} :: { [string]: string },
    coins = 0,
    -- How many events are running, such as conversations. The player waits for them.
    busy = 0,
    -- A direction tapped during a step, to walk once the step ends.
    queued = nil :: string?,
    -- Seconds until walking into something can thud again.
    bump_cooldown = 0,
    -- How dark the screen is, from 0 to 1, while moving between maps.
    fade = 0,
    -- The map's name, shown on arriving, and when it started showing.
    banner = nil :: { text: string, start: number }?,
    time = 0,
    dialogue = dialogue,
    battle = battle,
    bag = bag,
    title = title,
    controls = controls,
    -- Whether the debug panel shows: F1 shows and hides it, with the map in `minimap.luau`.
    debugging = false,
    minimap = minimap,
}

-- The level of the map `name`, built the first time it's asked for.
local function level_named(name: string): world.Level
    local level = rpg.levels[name]
    if not level then
        local map = MAPS[name] or error(`there's no map called {name}`)
        level = world.build(name, wg.scene.load(map))
        rpg.levels[name] = level
    end
    return level
end

-- Puts the player on the map `name`, on cell `at`, facing `facing`.
local function enter(name: string, at: { number }, facing: string)
    local level = level_named(name)
    if rpg.level then
        world.remove(rpg.level, rpg.player)
    end
    rpg.level = level
    rpg.player.mover:place(at[1], at[2])
    characters.face(rpg.player, facing)
    world.add(level, rpg.player)
    if rpg.quest == "hunt" then
        world.add_foes(level)
    end
    rpg.queued = nil
    rpg.banner = { text = level.title, start = rpg.time }
    world.play_music(level, MUSIC_FADE)
end

-- Starts `f(...)` as a task, such as a conversation. The player waits until it's done, and then
-- the game saves what it changed, unless it's still on the title screen.
local function run_event(f, ...)
    rpg.busy += 1
    wg.spawn(function(...)
        local ok, err = pcall(f, ...)
        rpg.busy -= 1
        if not ok then
            error(err, 0)
        end
        if rpg.busy == 0 and not title.is_open() then
            progress.save()
        end
    end, ...)
end

-- Fades the screen to `target` darkness over `seconds`.
local function fade_to(target: number, seconds: number)
    local from, start = rpg.fade, rpg.time
    repeat
        wg.wait()
        local progress = math.min((rpg.time - start) / seconds, 1)
        rpg.fade = from + (target - from) * progress
    until progress >= 1
end

-- Takes the player through `exit` to another map.
local function travel(exit)
    fade_to(1, FADE_SECONDS)
    enter(exit.to, exit.arrive, exit.facing)
    fade_to(0, FADE_SECONDS)
end

-- Fights `character`, a creature, which turns on the player, then fades back to the map. A
-- beaten creature is gone for good; a player who lost wakes up in the village, restored.
local function encounter(character: characters.Character)
    local level = rpg.level :: world.Level
    character.talking = true
    -- It may have come up beside the player, so they turn to face each other.
    characters.face_toward(character, rpg.player)
    characters.face_toward(rpg.player, character)
    character.alert = true
    wg.audio.play(blip, { speed = 0.5 })
    wg.wait(ALERT_SECONDS)
    character.alert = false
    -- `battle.fight` takes itself off the screen if it fails.
    local ok, outcome = pcall(battle.fight, character.foe :: string)
    character.talking = false
    if not ok then
        error(outcome, 0)
    end

    fade_to(1, FADE_SECONDS)
    battle.close()
    if outcome == "lost" then
        rpg.hp = items.stats().max_hp
        enter(REVIVE.map, REVIVE.at, REVIVE.facing)
    elseif outcome == "won" then
        world.defeat(level, character)
    else
        character.calm_until = rpg.time + CALM_SECONDS
    end
    fade_to(0, FADE_SECONDS)
    if outcome == "lost" then
        story.revived()
    elseif outcome == "won" then
        story.defeated(character.foe :: string)
    end
end

-- Talks to `character`, who turns to face the player, or examines it if it has nothing to say.
local function talk(character: characters.Character)
    run_event(function()
        character.talking = true
        characters.face_toward(character, rpg.player)
        local ok, err = pcall(function()
            if character.talk then
                story.talk[character.talk](character)
            else
                dialogue.say(character.text or `It's {character.name}.`)
            end
        end)
        character.talking = false
        if not character.route then
            characters.face(character, character.home_facing)
        end
        if not ok then
            error(err, 0)
        end
    end)
end

-- What the player would do by pressing the interact key, facing what they face: "talk",
-- "fight", "examine", or nil when there's nothing in particular there. The ground can be
-- examined too, but it's not worth a prompt.
local function interaction(): string?
    local level = rpg.level :: world.Level
    local column, row = characters.facing_tile(rpg.player)
    local character = world.character_at(level, column, row)
    if character then
        return if character.foe then "fight" else "talk"
    elseif world.place_at(level, column, row) or world.has_object(level, column, row) then
        return "examine"
    end
    return nil
end

-- Finds what's hidden at `place`, on cell `column`, `row` of `level`, as the player examines it
-- for the first time.
local function find(level: world.Level, column: number, row: number, place)
    local found = place.find
    world.set_found(level, column, row)
    rpg.coins += found.coins or 0
    if found.item then
        items.give(found.item)
    end
    wg.audio.play(chime, { speed = 1.5 })
    dialogue.say(found.text)
end

-- Talks to whoever is in front of the player, or examines the cell there.
local function interact()
    local level = rpg.level :: world.Level
    local column, row = characters.facing_tile(rpg.player)
    local character = world.character_at(level, column, row)
    if character and character.foe then
        run_event(encounter, character)
        return
    elseif character then
        talk(character)
        return
    end
    local place = world.place_at(level, column, row)
    if place and place.find and not world.is_found(level, column, row) then
        run_event(find, level, column, row, place)
        return
    elseif place and place.event then
        run_event(story.events[place.event], place)
        return
    end
    local text = world.describe(level, column, row)
    if text then
        run_event(dialogue.say, text)
    end
end

-- The first direction whose action passes `test`, such as `input.held`.
local function direction_where(test: (string) -> boolean): string?
    for _, direction in DIRECTIONS do
        if test(direction) then
            return direction
        end
    end
    return nil
end

-- Walks the player with the keys, a tile at a time.
local function walk()
    local player = rpg.player
    local held = direction_where(wg.input.held)
    -- A tap shorter than a frame is pressed but never held, so presses count too.
    local pressed = direction_where(wg.input.pressed)
    local queued = rpg.queued
    rpg.queued = nil
    local direction = held or pressed or queued
    if not direction then
        return
    end
    local level = rpg.level :: world.Level
    local stepped = characters.step(player, direction, world.blocker(level, player))
    -- Walking into something thuds, but only now and then while the key is held.
    if not stepped and (held or pressed) and rpg.bump_cooldown == 0 then
        wg.audio.play(bump)
        rpg.bump_cooldown = BUMP_SECONDS
    end
end

-- Leaves the title screen for a new game, from the start.
local function new_game()
    title.close()
    enter(START.map, START.at, START.facing)
end

-- Leaves the title screen for the saved game, where the player was when it saved.
local function continue_game()
    local data = progress.load() or error("there's no saved game to continue")
    title.close()
    progress.restore(data, level_named)
    story.restore()
    enter(data.map, data.at, data.facing)
end

-- Asks before starting a new game over a saved one, which the new one's first save replaces.
local function start_over()
    local answer = dialogue.ask(
        "Start a new game? The one you saved will be lost.",
        { "Start over", "Back" }
    )
    if answer == 1 then
        new_game()
    end
end

-- Lets the player pick from the title screen's menu.
local function update_title(dt: number)
    if dialogue.is_open() then
        dialogue.update(dt)
        return
    elseif rpg.busy > 0 then
        return
    elseif controls.is_open() then
        controls.update()
        return
    end
    local picked = title.update()
    if picked == CONTINUE then
        continue_game()
    elseif picked == NEW_GAME and progress.load() then
        run_event(start_over)
    elseif picked == NEW_GAME then
        new_game()
    elseif picked == CONTROLS then
        controls.open()
    end
end

-- The maps the debug panel jumps to, in order.
local ARRIVAL_MAPS = {}
for _, arrival in ARRIVALS do
    table.insert(ARRIVAL_MAPS, arrival.map)
end

-- Puts the player on the map `name`, where they'd arrive.
local function go_to(name: string)
    for _, arrival in ARRIVALS do
        if arrival.map == name then
            enter(arrival.map, arrival.at, arrival.facing)
        end
    end
end

function update(dt: number)
    rpg.time += dt
    if title.is_open() then
        update_title(dt)
        return
    end
    rpg.bump_cooldown = math.max(rpg.bump_cooldown - dt, 0)
    if wg.input.key_pressed("F1") then
        rpg.debugging = not rpg.debugging
    end
    if rpg.debugging then
        debug_panel.update(ARRIVAL_MAPS, go_to)
    end
    -- The map stands still during a battle.
    if battle.is_active() then
        battle.update(dt)
        dialogue.update(dt)
        return
    end
    local level = rpg.level :: world.Level
    for _, character in level.characters do
        characters.update(character, dt)
    end
    if dialogue.is_open() then
        dialogue.update(dt)
        return
    end
    if rpg.busy > 0 then
        return
    end

    local player = rpg.player
    if player.mover:is_moving() then
        -- Presses last one frame, so remember a tap made mid-step for when the step ends.
        local pressed = direction_where(wg.input.pressed)
        if pressed then
            rpg.queued = pressed
        end
        return
    end
    local exit = world.exit_at(level, player.mover:tile())
    local foe = world.foe_beside(level, player, rpg.time)
    if exit then
        run_event(travel, exit)
    elseif foe then
        run_event(encounter, foe)
    elseif wg.input.pressed("interact") then
        interact()
    elseif wg.input.pressed("menu") then
        run_event(bag.visit)
    else
        walk()
    end
end

-- Draws `text` on a dark panel, with its top-left corner at `x`, `y`.
local function label(text: string, x: number, y: number, color)
    local width, height = font:measure(text)
    wg.graphics.fill_rect(x - 3, y - 2, width + 6, height + 2, HUD_PANEL)
    wg.graphics.draw_text(font, text, x, y, color)
end

local function draw_hud()
    -- The bag shows the player's stats in its own panel.
    if bag.open then
        return
    end
    label(OBJECTIVES[rpg.quest], 5, 4, TEXT)

    if story.reached(SHOW_STATS) then
        -- Hit points and coins, in the top-right corner.
        local stats = `HP {rpg.hp}/{items.stats().max_hp}   {rpg.coins} coins`
        label(stats, WIDTH - 5 - font:measure(stats), 4, TEXT)
    end

    local banner = rpg.banner
    if banner then
        local age = rpg.time - banner.start
        local fade_in = age / BANNER_FADE
        local fade_out = (BANNER_SECONDS - age) / BANNER_FADE
        local alpha = math.clamp(math.min(fade_in, fade_out), 0, 1)
        if alpha > 0 then
            local title = font:scaled(2)
            local width, height = title:measure(banner.text)
            local x, y = math.round((WIDTH - width) / 2), 24
            local backing = wg.graphics.color(HUD_PANEL, alpha)
            wg.graphics.fill_rect(x - 6, y - 4, width + 12, height + 4, backing)
            wg.graphics.draw_text(title, banner.text, x, y, wg.graphics.color(TEXT, alpha))
        end
    end

    local action = if rpg.busy == 0 and not dialogue.is_open() then interaction() else nil
    if action then
        -- Named by the key the player chose for it, above the debug panel's bar while it shows.
        local prompt = `{controls.first("interact")}: {action}`
        local width, height = font:measure(prompt)
        local bottom = if rpg.debugging then HEIGHT - debug_panel.BAR else HEIGHT
        label(prompt, math.round((WIDTH - width) / 2), bottom - height - 4, TEXT)
    end
end

-- Draws the map, its characters and the HUD.
local function draw_world()
    wg.graphics.clear(BACKGROUND)
    local level = rpg.level :: world.Level
    local x, y = characters.position(rpg.player, level.map)
    wg.graphics.set_camera(x + TILE / 2, y + TILE / 2, level.map:bounds())
    wg.graphics.draw_scene(level.map)
    for _, character in level.characters do
        characters.draw(character, level.map)
        if character.alert then
            -- A "!" over its head.
            local width, height = font:measure("!")
            local alert_x, alert_y = characters.position(character, level.map)
            alert_x += (TILE - width) / 2
            alert_y -= height
            wg.graphics.fill_rect(alert_x - 2, alert_y - 1, width + 4, height + 1, HUD_PANEL)
            wg.graphics.draw_text(font, "!", alert_x, alert_y, ALERT)
        end
    end

    wg.graphics.set_camera(nil)
    draw_hud()
end

function draw()
    if title.is_open() then
        title.draw(controls.is_open())
        controls.draw()
        dialogue.draw()
        return
    end
    local state = battle.state
    -- A battle covers the map once its opening flash is over.
    if not state or state.phase == "flash" then
        draw_world()
    end
    battle.draw()
    bag.draw()
    dialogue.draw()
    if rpg.fade > 0 then
        wg.graphics.fill_rect(0, 0, WIDTH, HEIGHT, wg.graphics.color(SHADE, rpg.fade))
    end
end

function gui(ui: Ui)
    if rpg.debugging then
        debug_panel.gui(ui, ARRIVAL_MAPS, go_to)
    end
end

title.open(if progress.load() then { CONTINUE, NEW_GAME, CONTROLS } else { NEW_GAME, CONTROLS })
