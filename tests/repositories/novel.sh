#!/usr/bin/env bash
# Makes `novel/git` again: the repository the tests of `folders::repository` read, as git wrote
# it, which is what `.git` holds, under a name git will keep. Run it with git on the PATH:
#
#     tests/repositories/novel.sh
#
# What it commits, by whom and when is fixed, so the commits are the same each time. Only how
# they're packed may differ between gits, and the tests read them either way.
#
# A writer's novel: two chapters and their research. Eight commits, a day apart:
#
#     1  Begin the novel               master        chapters/01-arrival.md, research/inns.md
#     2  Arrive by the harbor road     master        01-arrival.md
#     3  Add the inn                   master        chapters/02-the-inn.md
#     4  Arrive at night instead       second-draft  01-arrival.md
#     5  Light the lamps               second-draft  01-arrival.md
#     6  Note what harbors charge      notes/harbor  research/inns.md
#     7  Name the innkeeper            master        02-the-inn.md
#     8  Merge the harbor notes        master        a merge of 7 and 6
#
# The tag `start` is the first commit, and `v1`, with a message of its own, the third. The first
# three commits are in a pack whose changes name the objects they change, and whose refs are in
# `packed-refs`; the next three in a pack whose changes say how far back theirs are; and the
# last two are files of their own, as are the refs made or moved after the first pack. `master`
# is checked out.
set -euo pipefail
cd "$(dirname "$0")"
rm -rf novel work
mkdir work
cd work

git init --quiet --initial-branch=master .
git config user.name "A Writer"
git config user.email "writer@example.com"
git config core.autocrlf false
git config commit.gpgsign false
git config tag.gpgsign false
git config gc.auto 0

day=0
# Commits what's added, with the message `$1`, a day after the commit before.
commit() {
    local when="$((1700000000 + day * 86400)) +0000"
    day=$((day + 1))
    GIT_AUTHOR_DATE="$when" GIT_COMMITTER_DATE="$when" git commit --quiet -m "$1"
}

# The arrival, whose second paragraph is `$1`, and whose last `$2`.
arrival() {
    cat > chapters/01-arrival.md <<END
# Arrival

The coach put her down where the road gave out, a mile short of the town, and the driver would
not be argued with. He had a horse to think of. She had a trunk, a letter of introduction that
the rain had got at, and shoes bought for a city.

$1

There were gulls over the roofs before there were roofs, and then the smell of the place: tar,
and fish, and coal smoke lying low under the cloud. Nobody she passed looked at her twice. She
had expected to be a stranger here, and found she was not even that yet.

$2
END
}

# The inn, whose keeper is called `$1`.
inn() {
    cat > chapters/02-the-inn.md <<END
# The Inn

The sign had lost its paint to the weather, so that the anchor on it was a shape cut in the
board and nothing more. Inside it was warm, and smelled of onions.

$1 looked up from the ledger, and down at the trunk, and at the water coming off it onto the
flags, and said that there was a room, if she did not mind the stairs.

She did not mind the stairs. She minded the price, and said so, and was told what the harbor
charged for less.
END
}

mkdir chapters research
arrival "She walked in by the fields, which was a mistake, since the fields were mostly water." \
    "The inn was at the bottom of the hill, where everything in the town ended up."
cat > research/inns.md <<END
# Inns

- A room with a fire: a shilling a night, more in winter.
- Stabling is charged apart, and nobody asks where the horse came from.
- The keeper holds the letters for the coach, and reads the outsides of all of them.
END
git add .
commit "Begin the novel"
git tag start

arrival "She walked in by the harbor road, which was longer, and paved, and went past the yards." \
    "The inn was at the bottom of the hill, where everything in the town ended up."
git add .
commit "Arrive by the harbor road"

inn "The keeper"
git add .
commit "Add the inn"
GIT_COMMITTER_DATE="1700180000 +0000" git tag --annotate v1 --message "The first draft"

git -c repack.useDeltaBaseOffset=false repack -a -d --quiet
git pack-refs --all

git checkout --quiet -b second-draft
arrival "She walked in by the harbor road, which was longer, and paved, and went past the yards." \
    "It was dark by the time she found the inn, and she found it by its noise."
git add .
commit "Arrive at night instead"
arrival "She walked in by the harbor road, which was longer, and paved, and went past the yards." \
    "The lamps were lit by the time she found the inn, and she found it by its noise."
git add .
commit "Light the lamps"

git checkout --quiet -b notes/harbor master
cat >> research/inns.md <<END
- The harbor charges a berth by the tide, and a bed in the sail loft by the night.
END
git add .
commit "Note what harbors charge"

git repack -d --quiet

git checkout --quiet master
inn "Marrow, who kept the place,"
git add .
commit "Name the innkeeper"
git merge --quiet --no-ff --no-commit notes/harbor
commit "Merge the harbor notes"

# What a repository is read from, and nothing a work tree or a person needs.
cd ..
mkdir -p novel/git
for kept in HEAD config packed-refs objects refs; do
    cp -r "work/.git/$kept" "novel/git/$kept"
done
rm -rf novel/git/objects/info novel/git/objects/pack/*.rev work
find novel/git -type d -empty -delete
# Git keeps packs from being written, which a test that copies one then changes it needs.
chmod -R u+w novel/git
find novel/git -type f | sort
