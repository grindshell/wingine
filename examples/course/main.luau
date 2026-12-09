-- A course to run around in 3D, written entirely in Luau: up the stairs onto the platform, down
-- the slope, onto the block, and around the crates, picking up the coins. Walk with the arrow keys,
-- WASD or a gamepad's stick, and jump with Space or the gamepad's bottom button. Push the crates:
-- off the platform, or into the stack, which topples. The mouse wheel brings the camera closer, or
-- takes it farther away.
--
-- The course is a scene, `course.scene.luau`, which the editor edits: a 3D view of models from
-- Kenney's Prototype Kit. This script makes it physical with `physics.world_3d()`:
--
-- - Nodes tagged `solid` are fixed bodies, solid where their models' triangles are, so the stairs
--   are stairs and the slope a slope.
-- - Nodes tagged `crate` are dynamic bodies, boxes that fall, tumble and come to rest, moving
--   their nodes as the world steps. One pushed off the edge falls away and is gone.
-- - The player is a character: an upright cylinder the size of its model, which `world:walk`
--   walks across the ground, up the stairs and the slope, along the walls, and into the crates,
--   pushing them. This script keeps how fast it's falling, and jumps.
-- - Under the course, `fall` is a sensor, an area nothing bumps into: the player in it has fallen
--   off, and starts again, and crates in it are gone.
--
-- The world tells where things are, too. A ray straight down from the player puts its shadow on
-- whatever is below, so a jump shows where it lands. The coins aren't bodies: they spin, and the
-- player picks one up by coming near it, into a ball around it.
--
-- The view has fog and a sky, the scene's: the course fades into the sky with its distance from
-- the camera, most at its far side and with the camera far off, and what it fades into is the sky
-- it's seen against, a pale haze toward the horizon and bluer under it. Its sun casts shadows, the
-- scene's too (`lighting.shadows`): everything in the course shades what's behind it from the
-- sun, out to 16 units from what the camera looks at, which is all of it. The shadow under the
-- player isn't the sun's: it's a mesh, drawn straight below, which casts none.
--
-- The player's node is where the player is, for the world, but the figure the game draws there
-- is posed by the figurine's own animations, which a scene's model doesn't play. Each part of
-- the figurine is placed by a node, which its clips turn:
--
-- - It stands idly, and walks as it moves, mixing one into the other as it starts and stops.
-- - Once it has a coin, it holds it up in its right hand: the clip that holds something out is
--   mixed in from the right arm down (`pose:mix(holding, 1, "arm-right")`), so the rest of it
--   still walks, and the coin is drawn where the hand is (`pose:placed`), turned as the arm is
--   (`axes`).
-- - Its head turns toward the nearest coin it hasn't found, as far as a neck turns
--   (`pose:turn`).
-- - With every coin found, it nods yes, twice, fading in from the pose it found the last one in,
--   a copy kept then (`pose:copy()`), and back out to what it's doing.
--
-- Run with `cargo run -- examples/course`. The models are Kenney's Prototype Kit
-- (<https://kenney.nl/assets/prototype-kit>, CC0). The game's state is in the global table
-- `course`, where tests can see it.

local wg = require("@wingine")

local level = wg.scene.load("course.scene.luau")
local view = level:find("view") :: SceneNode
local player = view:find("player") :: SceneNode
local shadow = view:find("shadow") :: SceneNode
local fall = view:find("fall") :: SceneNode

wg.input.bind("left", { "Left", "A", "DPadLeft", "LeftStickLeft" })
wg.input.bind("right", { "Right", "D", "DPadRight", "LeftStickRight" })
wg.input.bind("up", { "Up", "W", "DPadUp", "LeftStickUp" })
wg.input.bind("down", { "Down", "S", "DPadDown", "LeftStickDown" })
wg.input.bind("jump", { "Space", "South" })

-- Units a second the player walks, and how fast it rises as it jumps.
local SPEED = 2.5
local JUMP = 5.5
-- How fast the player's falling speeds up, each second: faster than the crates fall, as games'
-- characters do, so jumps are quick.
local GRAVITY = 18
-- How near the player a coin must come to be picked up: how far a ball around the coin reaches.
local REACH = 0.25
-- How high the player's middle is over its feet, where its shadow's ray starts.
local MIDDLE = 0.35
-- How far above what's below the shadow lies, so it isn't hidden in it.
local SHADOW_LIFT = 0.01
local DOWN = vector.create(0, -1, 0)
-- How fast the coins spin, in radians a second, and how far and fast they bob.
local SPIN = 3
local BOB = 0.05
-- Where the camera is from the point it looks at, a little over the player's feet.
local CAMERA_OFFSET = vector.create(0, 4.5, 5.5)
local LOOK_ABOVE = vector.create(0, 0.4, 0)
-- How much nearer each notch of the mouse wheel turned away brings the camera, and how near and
-- far it goes, as fractions of `CAMERA_OFFSET`.
local ZOOM_STEP = 0.85
local NEAREST = 0.4
local FARTHEST = 2
-- How quickly the figure takes up walking as it starts and leaves off as it stops: the part of
-- the rest of the way it goes in a second, were it to keep going at that rate.
local STRIDE_EASE = 10
-- How far the figure's head turns toward a coin each way, in radians, and how quickly.
local LOOK_MAX = 1.1
local LOOK_EASE = 6
local UP = vector.create(0, 1, 0)
-- How far down its arm, from the shoulder, its hand holds a coin, and how big a coin it holds,
-- as a part of the coins' own size.
local HAND = 0.28
local HELD = 0.6
-- How many times the figure nods at the end, and over how many seconds it fades into and out of
-- nodding.
local NODS = 2
local NOD_FADE = 0.25

local world = wg.physics.world_3d()
for _, node in view:tagged("solid") do
    world:add(node)
end
local crates = view:tagged("crate")
for _, crate in crates do
    world:add(crate, { body = "dynamic", shape = "box", density = 2 })
end
world:add(player, {
    character = { radius = 0.2, height = 0.7, step = 0.3, slope = 0.9, mass = 1 },
})
world:add(fall, { sensor = true, shape = "box" })
-- The shadow's ray goes through the player.
local SHADOW_RAY = { except = player }
-- The game draws the figure itself, posed.
player:set_visible(false)

local figurine = wg.graphics.load_model("models/figurine.glb")
local coin_model = wg.graphics.load_model("models/coin.glb")
local IDLE = assert(figurine:clip("idle"))
local WALK = assert(figurine:clip("walk"))
local HOLD = assert(figurine:clip("holding-right"))
local NOD = assert(figurine:clip("emote-yes"))
-- Poses of a clip each, mixed into the one drawn.
local walking = assert(figurine:new_pose())
local holding = assert(figurine:new_pose())
local nodding = assert(figurine:new_pose())
holding:sample(HOLD, 0)

type Coin = { node: SceneNode, home: vector, found: boolean }
local coins: { Coin } = {}
for _, node in view:tagged("coin") do
    table.insert(coins, { node = node, home = node:position_3d(), found = false })
end

course = {
    level = level,
    view = view,
    world = world,
    player = player,
    shadow = shadow,
    fall = fall,
    start = player:position_3d(),
    -- How fast the player is rising, or falling if it's negative, in units a second.
    rising = 0,
    -- Whether the player ended its last walk on the ground, where it can jump.
    grounded = true,
    -- Which way the player faces, in radians about `y`, from facing the camera.
    facing = 0,
    -- How far the camera is from the player, as a fraction of `CAMERA_OFFSET`.
    zoom = 1,
    -- Seconds the player has been walking without stopping, for its stride.
    walk_time = 0,
    crates = crates,
    coins = coins,
    found = 0,
    -- Whether every coin has been found.
    done = false,
    time = 0,
    figurine = figurine,
    -- The pose the figure is drawn in, worked out each update.
    pose = assert(figurine:new_pose()),
    -- How far it walks rather than stands, from 0 to 1.
    stride = 0,
    -- How far its head is turned toward a coin, in radians about its up, from ahead.
    look = 0,
    -- When it found the last coin, and the pose it was in then, which its nod fades in from.
    finished_at = nil :: number?,
    finished_in = nil :: Pose?,
}

-- Where the player's feet are.
function course.feet(): vector
    return player:position_3d()
end

-- The view's camera, following the player.
function course.camera()
    local target = course.feet() + LOOK_ABOVE
    return { position = target + CAMERA_OFFSET * course.zoom, target = target }
end

-- Brings the camera nearer as the mouse wheel turns away from the player, and takes it farther as
-- it turns toward them.
local function zoom()
    local _, turned = wg.input.wheel()
    course.zoom = math.clamp(course.zoom * ZOOM_STEP ^ turned, NEAREST, FARTHEST)
end

-- Walks the player by the keys held, as fast diagonally as straight, falling unless it's on the
-- ground, and jumping off it.
local function walk(dt: number)
    local across = wg.input.axis("left", "right")
    local along = wg.input.axis("up", "down")
    local length = math.sqrt(across * across + along * along)
    if length > 1 then
        across /= length
        along /= length
    end
    if course.grounded and wg.input.pressed("jump") then
        course.rising = JUMP
    end
    course.rising -= GRAVITY * dt
    local motion = vector.create(across * SPEED * dt, course.rising * dt, along * SPEED * dt)
    local moved, grounded = world:walk(player, motion)
    course.grounded = grounded
    if grounded or (course.rising > 0 and moved.y < motion.y / 2) then
        -- On the ground, or bumped its head.
        course.rising = 0
    end
    if across ~= 0 or along ~= 0 then
        -- Facing the way it walks, from facing `+z`, toward the camera.
        course.facing = wg.exact.atan2(across, along)
        course.walk_time += dt
    else
        course.walk_time = 0
    end
    player:set_orientation(course.facing)
end

-- Whether `nodes` has the player among them.
local function has_player(nodes: { SceneNode }): boolean
    for _, node in nodes do
        if node == player then
            return true
        end
    end
    return false
end

-- Spins the coins and picks up those the player comes near.
local function collect()
    for i, coin in coins do
        if coin.found then
            continue
        end
        local bob = math.sin(course.time * 2 + i) * BOB
        coin.node:set_position_3d(coin.home + vector.create(0, bob, 0))
        coin.node:set_orientation(course.time * SPIN + i)
        if has_player(world:overlap_ball(coin.home, REACH)) then
            coin.found = true
            coin.node:set_visible(false)
            course.found += 1
            course.done = course.found == #coins
            if course.done then
                course.finished_at = course.time
                course.finished_in = course.pose:copy()
            end
        end
    end
end

-- Starts the player again if it has fallen off the course, into `fall`, and takes away crates
-- that have.
local function catch_fallen()
    for _, node in world:inside(fall) do
        if node == player then
            player:set_position_3d(course.start)
            course.rising = 0
            continue
        end
        for i, crate in course.crates do
            if crate == node then
                crate:remove()
                table.remove(course.crates, i)
                break
            end
        end
    end
end

-- Puts the shadow on whatever is below the player, tilted as that is, or hides it over nothing.
local function cast_shadow()
    local hit = world:ray(course.feet() + vector.create(0, MIDDLE, 0), DOWN, SHADOW_RAY)
    shadow:set_visible(hit ~= nil)
    if hit then
        shadow:set_position_3d(hit.point + hit.normal * SHADOW_LIFT)
        -- Rolled, then pitched, so its up is the normal.
        local normal = hit.normal
        shadow:set_orientation(0, math.atan2(normal.z, normal.y), math.asin(-normal.x))
    end
end

-- The nearest coin to `point` that hasn't been found, if any hasn't.
local function nearest_coin(point: vector): Coin?
    local nearest: Coin? = nil
    local distance = math.huge
    for _, coin in coins do
        local away = vector.magnitude(coin.node:position_3d() - point)
        if not coin.found and away < distance then
            nearest, distance = coin, away
        end
    end
    return nearest
end

-- Poses the figure for this update.
local function pose_figure(dt: number)
    local pose = course.pose
    -- Standing, and walking as it moves on the ground.
    local moving = if course.walk_time > 0 and course.grounded then 1 else 0
    course.stride += (moving - course.stride) * math.min(dt * STRIDE_EASE, 1)
    pose:sample(IDLE, course.time % IDLE:duration())
    walking:sample(WALK, course.walk_time % WALK:duration())
    pose:mix(walking, course.stride)

    -- Holding up what it has found, from its right shoulder down.
    if course.found > 0 then
        pose:mix(holding, 1, "arm-right")
    end

    -- Nodding, fading in from the pose it found the last coin in, and out to what it's doing.
    local finished_at, finished_in = course.finished_at, course.finished_in
    if finished_at and finished_in then
        local into = course.time - finished_at
        local length = NOD:duration() * NODS
        if into < length then
            nodding:sample(NOD, into % NOD:duration())
            if into < NOD_FADE then
                nodding:mix(finished_in, 1 - into / NOD_FADE)
            end
            pose:mix(nodding, math.min((length - into) / NOD_FADE, 1))
        end
    end

    -- Its head turned toward the nearest coin it hasn't found, as far as it turns.
    local toward = 0
    local head = pose:placed("head", course.feet(), { yaw = course.facing })
    local coin = if head then nearest_coin(head) else nil
    if head and coin then
        local to = coin.node:position_3d() - head
        -- From where it faces, the short way round.
        local turn = math.atan2(to.x, to.z) - course.facing
        turn = (turn + math.pi) % (2 * math.pi) - math.pi
        toward = math.clamp(turn, -LOOK_MAX, LOOK_MAX)
    end
    course.look += (toward - course.look) * math.min(dt * LOOK_EASE, 1)
    pose:turn("head", UP, course.look)
end

function update(dt: number)
    course.time += dt
    zoom()
    walk(dt)
    world:step(dt)
    catch_fallen()
    collect()
    cast_shadow()
    pose_figure(dt)
end

local font = wg.graphics.default_font()

function draw()
    -- The view's sky covers the canvas.
    wg.graphics.clear("#000000")
    view:set_camera(course.camera())
    wg.graphics.draw_scene(level)

    -- The figure where the player is, turned the way it faces, in the view the scene drew last,
    -- and a coin in its hand once it has one.
    local feet = course.feet()
    local facing = { yaw = course.facing }
    wg.graphics.draw_model(figurine, feet, { yaw = course.facing, pose = course.pose })
    if course.found > 0 then
        local shoulder, x, y, z = course.pose:placed("arm-right", feet, facing)
        if shoulder and x and y and z then
            -- Down the arm from the shoulder, standing up out of the hand, its face along the
            -- arm: the coin's `x` along the arm's `y`, its `y` along the arm's `z`, and its `z`
            -- along the arm's `x`.
            local axes = { y * HELD, z * HELD, x * HELD }
            wg.graphics.draw_model(coin_model, shoulder - y * HAND, { axes = axes })
        end
    end

    -- The HUD, over the view.
    local width = wg.graphics.size()
    wg.graphics.fill_rect(0, 0, width, 14, "#00000080")
    wg.graphics.draw_text(font, `Coins: {course.found}/{#coins}`, 4, 3, "#ffffff")
    local hint = "Arrows walk, Space jumps"
    wg.graphics.draw_text(font, hint, width - font:measure(hint) - 4, 3, "#ffffff")
    if course.done then
        -- Over the figure's head, where the figurine has it.
        local message = "Every coin found!"
        local head = figurine:node("head", feet, facing) or feet
        local x, y = view:project(head + vector.create(0, 0.5, 0))
        if x and y then
            wg.graphics.draw_text(font, message, x - font:measure(message) / 2, y - 10, "#ffd870")
        end
    end
end
