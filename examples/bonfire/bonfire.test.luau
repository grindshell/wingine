-- The bonfire's tests, which `cargo run -- test examples/bonfire` runs, each against a fresh game
-- with no frames run yet. They read and change its state, the global `bonfire`, as it is.

local wg = require("@wingine")

test("the night starts as its scene lays it out", function()
    -- GPUs round blending a little differently, which adds up where the fire's flames stack
    -- dozens of layers, so the frame is compared without its particles. Hidden, they still burn,
    -- so the fire's glow is as bright.
    for _, path in { "stars", "camp/smoke", "camp/flames", "camp/sparks", "fireflies" } do
        bonfire.scene:find(path):set_visible(false)
    end
    sim.step()
    assert(sim.matches_screenshot("screenshots/start.png"))
end)

test("space puts the fire out and lights it again", function()
    sim.step()
    assert(bonfire.flames:particle_count() > 10, "burning")
    sim.tap("Space")
    assert(not bonfire.flames:is_emitting() and not bonfire.sparks:is_emitting())
    -- Its last flames die down, its last sparks fall, and its embers still smoke.
    wg.wait(2)
    assert_equal(bonfire.flames:particle_count(), 0)
    assert_equal(bonfire.sparks:particle_count(), 0)
    assert(bonfire.smoke:particle_count() > 0, "smoking")
    sim.tap("Space")
    wg.wait(0.5)
    assert(bonfire.flames:particle_count() > 10, "burning again")
end)

test("the fire crackles without a gap, and falls quiet once it's out", function()
    local crackle = bonfire.crackle
    sim.step()
    assert(crackle.stream:queued() > 0.05, "a little ahead")
    wg.wait(1)
    -- The mixer takes a sixtieth of a second at a time, or so.
    assert(crackle.stream:played() > 0.95, `{crackle.stream:played()} seconds played of 1`)
    assert(crackle.level > 0.5, "burning")
    sim.tap("Space")
    wg.wait(3)
    assert(crackle.level < 0.01, "out")
    assert(crackle.stream:is_playing(), "until it's lit again")
end)

test("a click in the sky sends a firework up to burst there", function()
    sim.step()
    sim.click(100, 40)
    assert_equal(#bonfire.rockets, 1)
    local rocket = bonfire.rockets[1]
    wg.wait(0.3)
    assert(not rocket.burst_yet, "still climbing")
    assert(rocket.trail:count() > 0, "leaving a trail")
    wg.wait(0.5)
    assert(rocket.burst_yet, "burst")
    assert(rocket.burst:count() > 0, "into sparks")
    local x, y = rocket.burst:position()
    assert_equal(x, 100)
    assert_equal(y, 40)
    -- Its sparks fade, and it's let go.
    wg.wait(2)
    assert_equal(#bonfire.rockets, 0)
end)

test("clicks on the meadow send nothing up", function()
    sim.step()
    sim.click(100, 150)
    assert_equal(#bonfire.rockets, 0)
end)
