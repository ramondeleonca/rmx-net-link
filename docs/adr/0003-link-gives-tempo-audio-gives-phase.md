# Link gives the tempo; listening to the master gives the beat position

Rekordbox shares its session tempo over Link, but a deck lines up with that session only while its own LINK button is on. So tempo comes from Link and the grid is slid onto the beat heard in the master. When detection is unsure the grid stays put. NUDGE and TAP always work. We rejected reading Rekordbox's memory (as rkbx_link does), because every Rekordbox update can break it.

Built and measured against Rekordbox's own beat grids, on 340 tracks for 45 seconds each, about a third of which were also in the sample used for tuning. A Grid that was already right stayed right in 94% of dance tracks. One at a random wrong place was put right in 47%. Without a limit that was 79%, but then 15% of right Grids were spoiled, nearly all by half a beat. Decks that follow Link start right, so not spoiling them matters more, and the DJ decides the rest with SET BEAT 1.
