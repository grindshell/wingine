--!native
-- The fire's sound, worked out as it burns: the air rushing through it, and crackles, more of them
-- the higher it burns. It's a stream, kept a little ahead of what's heard.

local wg = require("@wingine")

local crackle = {}

-- Samples a second: enough for sound up to 11 kHz, which is all a fire's has.
local RATE = 22050
-- Seconds of sound kept queued: enough to last through a slow frame, and little enough that the
-- fire is heard to die as it's seen to.
local AHEAD = 0.1
-- Crackles a second, while the fire burns as it does.
local CRACKLES = 14

crackle.stream = wg.audio.play_stream(RATE, { volume = 0.5, fade_in = 1 })
-- How high the fire is heard to burn, from 0 to 1, which follows how high it does.
crackle.level = 0

-- What's pushed each time, up to all that's kept queued.
local samples = buffer.create(math.ceil(AHEAD * RATE) * 4)
-- The air's sound, a slow wander, and how loud the last crackle still is.
local rush = 0
local snap = 0

-- Queues the sound of the fire burning as high as `burning`, from 0 to 1, up to `AHEAD` from now.
function crackle.update(burning: number)
    local count = math.max(math.ceil((AHEAD - crackle.stream:queued()) * RATE), 0)
    local level = crackle.level
    for i = 0, count - 1 do
        level += (burning - level) * 0.001
        rush += (math.random() * 2 - 1 - rush) * 0.02
        if math.random() < CRACKLES * level / RATE then
            snap = 0.1 + 0.6 * math.random()
        end
        snap *= 0.993
        buffer.writef32(samples, i * 4, rush * 2 * level + snap * (math.random() * 2 - 1))
    end
    crackle.level = level
    crackle.stream:push(samples, count)
end

return crackle
