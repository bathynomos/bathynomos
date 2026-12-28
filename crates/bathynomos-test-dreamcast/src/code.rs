//! The machine code of the test game, for the SH-4 of the console.

/// The program. It keeps the address of the bus of the controllers in r12, that of what ended
/// in r14 and the colour of the top of the picture in r11. `li` loads a number that follows it,
/// which the program jumps over, and `call` a function in the same way.
#[rustfmt::skip]
pub const GAME: [u16; 688] = [
    0xDF01, // 000 _start: li r15,0x8CF00000
    0xA003, // 002
    0x0009, // 004
    0x0009, // 006
    0x0000, // 008
    0x8CF0, // 00a
    0xDC01, // 00c li r12,0xA05F6C00            ; the bus of the controllers
    0xA003, // 00e
    0x0009, // 010
    0x0009, // 012
    0x6C00, // 014
    0xA05F, // 016
    0xDE01, // 018 li r14,0xA05F6900            ; what ended
    0xA003, // 01a
    0x0009, // 01c
    0x0009, // 01e
    0x6900, // 020
    0xA05F, // 022
    0xD101, // 024 li r1,DATA+REGISTERS
    0xA003, // 026
    0x0009, // 028
    0x0009, // 02a
    0x2004, // 02c
    0xAC01, // 02e
    0x6216, // 030 set: mov.l @r1+,r2
    0x2228, // 032 tst r2,r2
    0x8902, // 034 bt tiles
    0x6316, // 036 mov.l @r1+,r3
    0xAFFA, // 038 bra set
    0x2232, // 03a mov.l r3,@r2
    0xD101, // 03c tiles: li r1,0xA50F0000      ; 20 by 15 parts of the picture
    0xA003, // 03e
    0x0009, // 040
    0x0009, // 042
    0x0000, // 044
    0xA50F, // 046
    0xE200, // 048 mov #0,r2                    ; line
    0xE500, // 04a mov #0,r5                    ; where the list of the part is
    0xE300, // 04c row: mov #0,r3
    0x6423, // 04e tile: mov r2,r4
    0x4418, // 050 shll8 r4
    0x6033, // 052 mov r3,r0
    0x4008, // 054 shll2 r0
    0x240B, // 056 or r0,r4
    0x2142, // 058 mov.l r4,@r1
    0x1151, // 05a mov.l r5,@(4,r1)
    0xD401, // 05c li r4,0x80000000             ; no other list
    0xA003, // 05e
    0x0009, // 060
    0x0009, // 062
    0x0000, // 064
    0x8000, // 066
    0x1142, // 068 mov.l r4,@(8,r1)
    0x1143, // 06a mov.l r4,@(12,r1)
    0x1144, // 06c mov.l r4,@(16,r1)
    0x1145, // 06e mov.l r4,@(20,r1)
    0x7118, // 070 add #24,r1
    0x7520, // 072 add #32,r5
    0x7301, // 074 add #1,r3
    0xE014, // 076 mov #20,r0
    0x3300, // 078 cmp/eq r0,r3
    0x8BE8, // 07a bf tile
    0x7201, // 07c add #1,r2
    0xE00F, // 07e mov #15,r0
    0x3200, // 080 cmp/eq r0,r2
    0x8BE3, // 082 bf row
    0x71E8, // 084 add #-24,r1
    0x6012, // 086 mov.l @r1,r0                 ; the last one
    0xD201, // 088 li r2,0x80000000
    0xA003, // 08a
    0x0009, // 08c
    0x0009, // 08e
    0x0000, // 090
    0x8000, // 092
    0x202B, // 094 or r2,r0
    0x2102, // 096 mov.l r0,@r1
    0xD101, // 098 li r1,0xA0810000             ; a square wave
    0xA003, // 09a
    0x0009, // 09c
    0x0009, // 09e
    0x0000, // 0a0
    0xA081, // 0a2
    0xD201, // 0a4 li r2,0x10001000
    0xA003, // 0a6
    0x0009, // 0a8
    0x0009, // 0aa
    0x1000, // 0ac
    0x1000, // 0ae
    0xB186, // 0b0 bsr wave
    0xE319, // 0b2 mov #25,r3
    0xD201, // 0b4 li r2,0xF000F000
    0xA003, // 0b6
    0x0009, // 0b8
    0x0009, // 0ba
    0xF000, // 0bc
    0xF000, // 0be
    0xB17E, // 0c0 bsr wave
    0xE319, // 0c2 mov #25,r3
    0xD101, // 0c4 li r1,DATA+SOUND
    0xA003, // 0c6
    0x0009, // 0c8
    0x0009, // 0ca
    0x2200, // 0cc
    0xAC01, // 0ce
    0xD201, // 0d0 li r2,0xA0700000
    0xA003, // 0d2
    0x0009, // 0d4
    0x0009, // 0d6
    0x0000, // 0d8
    0xA070, // 0da
    0xE312, // 0dc mov #18,r3
    0x6016, // 0de tone: mov.l @r1+,r0
    0x2202, // 0e0 mov.l r0,@r2
    0x7204, // 0e2 add #4,r2
    0x4310, // 0e4 dt r3
    0x8BFA, // 0e6 bf tone
    0xD201, // 0e8 li r2,0xA0700000
    0xA003, // 0ea
    0x0009, // 0ec
    0x0009, // 0ee
    0x0000, // 0f0
    0xA070, // 0f2
    0xD001, // 0f4 li r0,0xC201
    0xA003, // 0f6
    0x0009, // 0f8
    0x0009, // 0fa
    0xC201, // 0fc
    0x0000, // 0fe
    0x2202, // 100 mov.l r0,@r2
    0xE703, // 102 mov #3,r7                    ; the drive has no request yet
    0xD001, // 104 call bios
    0xA003, // 106
    0x0009, // 108
    0x0009, // 10a
    0x0534, // 10c                               ; the first call goes through `language`
    0x8C01, // 10e
    0x400B, // 110
    0x0009, // 112
    0xE2FF, // 114 mov #-1,r2                   ; no disc known
    0xD101, // 116 li r1,DISC
    0xA002, // 118
    0x0009, // 11a
    0x0010, // 11c
    0xAC03, // 11e
    0x2120, // 120 mov.b r2,@r1
    0xD401, // 122 li r4,DATA+VIBRATE
    0xA002, // 124
    0x0009, // 126
    0x2380, // 128
    0xAC01, // 12a
    0xD001, // 12c call send
    0xA003, // 12e
    0x0009, // 130
    0x0009, // 132
    0x03DA, // 134
    0x8C01, // 136
    0x400B, // 138
    0x0009, // 13a
    0xD401, // 13c li r4,DATA+LOAD
    0xA003, // 13e
    0x0009, // 140
    0x0009, // 142
    0x2400, // 144
    0xAC01, // 146
    0xD001, // 148 call send
    0xA003, // 14a
    0x0009, // 14c
    0x0009, // 14e
    0x03DA, // 150
    0x8C01, // 152
    0x400B, // 154
    0x0009, // 156
    0xD101, // 158 li r1,FRAMES+0x400
    0xA003, // 15a
    0x0009, // 15c
    0x0009, // 15e
    0x0400, // 160
    0xAC03, // 162
    0xDB01, // 164 li r11,0xFFFF0000            ; red
    0xA003, // 166
    0x0009, // 168
    0x0009, // 16a
    0x0000, // 16c
    0xFFFF, // 16e
    0x5013, // 170 mov.l @(12,r1),r0
    0xD201, // 172 li r2,0x48545248             ; HRTH
    0xA002, // 174
    0x0009, // 176
    0x5248, // 178
    0x4854, // 17a
    0x3200, // 17c cmp/eq r0,r2
    0x8B07, // 17e bf keep
    0xDB01, // 180 li r11,0xFF0000FF            ; blue
    0xA003, // 182
    0x0009, // 184
    0x0009, // 186
    0x00FF, // 188
    0xFF00, // 18a
    0xA024, // 18c bra saved
    0x0009, // 18e nop
    0xD101, // 190 keep: li r1,DATA+COURSE
    0xA003, // 192
    0x0009, // 194
    0x0009, // 196
    0x22B0, // 198
    0xAC01, // 19a
    0x6012, // 19c mov.l @r1,r0
    0x8803, // 19e cmp/eq #3,r0                 ; keeps no save
    0x891A, // 1a0 bt saved
    0xDD01, // 1a2 li r13,DATA+STORE
    0xA002, // 1a4
    0x0009, // 1a6
    0x2500, // 1a8
    0xAC01, // 1aa
    0xEA05, // 1ac mov #5,r10
    0x64D3, // 1ae part: mov r13,r4
    0xD001, // 1b0 call send
    0xA003, // 1b2
    0x0009, // 1b4
    0x0009, // 1b6
    0x03DA, // 1b8
    0x8C01, // 1ba
    0x400B, // 1bc
    0x0009, // 1be
    0xD001, // 1c0 call field
    0xA003, // 1c2
    0x0009, // 1c4
    0x0009, // 1c6
    0x03CC, // 1c8
    0x8C01, // 1ca
    0x400B, // 1cc
    0x0009, // 1ce
    0x7D7F, // 1d0 add #127,r13
    0x7D19, // 1d2 add #25,r13
    0x4A10, // 1d4 dt r10
    0x8BEA, // 1d6 bf part
    0xD101, // 1d8 saved: li r1,DATA+COURSE
    0xA003, // 1da
    0x0009, // 1dc
    0x0009, // 1de
    0x22B0, // 1e0
    0xAC01, // 1e2
    0x6012, // 1e4 mov.l @r1,r0
    0x8802, // 1e6 cmp/eq #2,r0
    0x8B00, // 1e8 bf runs
    0xFFFD, // 1ea .word 0xFFFD                 ; no instruction of the processor
    0x8801, // 1ec runs: cmp/eq #1,r0
    0x8B08, // 1ee bf frame
    0xE401, // 1f0 mov #1,r4                    ; back to the menu of the console
    0xD001, // 1f2 li r0,0x8C0000E0
    0xA002, // 1f4
    0x0009, // 1f6
    0x00E0, // 1f8
    0x8C00, // 1fa
    0x6002, // 1fc mov.l @r0,r0
    0x402B, // 1fe jmp @r0
    0x0009, // 200 nop
    0xD401, // 202 frame: li r4,DATA+CONTROLLERS
    0xA002, // 204
    0x0009, // 206
    0x2300, // 208
    0xAC01, // 20a
    0xD001, // 20c call send
    0xA003, // 20e
    0x0009, // 210
    0x0009, // 212
    0x03DA, // 214
    0x8C01, // 216
    0x400B, // 218
    0x0009, // 21a
    0xD001, // 21c call drive
    0xA003, // 21e
    0x0009, // 220
    0x0009, // 222
    0x040C, // 224
    0x8C01, // 226
    0x400B, // 228
    0x0009, // 22a
    0xD001, // 22c li r0,0x80000000             ; a new list of shapes
    0xA003, // 22e
    0x0009, // 230
    0x0009, // 232
    0x0000, // 234
    0x8000, // 236
    0xD101, // 238 li r1,0xA05F8144
    0xA003, // 23a
    0x0009, // 23c
    0x0009, // 23e
    0x8144, // 240
    0xA05F, // 242
    0x2102, // 244 mov.l r0,@r1
    0x6012, // 246 mov.l @r1,r0
    0xD001, // 248 li r0,0xFF000038
    0xA003, // 24a
    0x0009, // 24c
    0x0009, // 24e
    0x0038, // 250
    0xFF00, // 252
    0xE110, // 254 mov #0x10,r1
    0x2012, // 256 mov.l r1,@r0
    0x1011, // 258 mov.l r1,@(4,r0)
    0xDA01, // 25a li r10,0xE0000000
    0xA002, // 25c
    0x0009, // 25e
    0x0000, // 260
    0xE000, // 262
    0xD701, // 264 li r7,DATA+PLAIN
    0xA003, // 266
    0x0009, // 268
    0x0009, // 26a
    0x2260, // 26c
    0xAC01, // 26e
    0xD001, // 270 call shape
    0xA003, // 272
    0x0009, // 274
    0x0009, // 276
    0x03F6, // 278
    0x8C01, // 27a
    0x400B, // 27c
    0x0009, // 27e
    0x64B3, // 280 mov r11,r4
    0xE100, // 282 mov #0,r1
    0xE200, // 284 mov #0,r2
    0xD301, // 286 li r3,640
    0xA002, // 288
    0x0009, // 28a
    0x0280, // 28c
    0x0000, // 28e
    0xD501, // 290 li r5,TOP
    0xA003, // 292
    0x0009, // 294
    0x0009, // 296
    0x0082, // 298
    0x0000, // 29a
    0xD001, // 29c call square
    0xA003, // 29e
    0x0009, // 2a0
    0x0009, // 2a2
    0x04BE, // 2a4
    0x8C01, // 2a6
    0x400B, // 2a8
    0x0009, // 2aa
    0xE100, // 2ac mov #0,r1                    ; a column for each player
    0xD601, // 2ae li r6,FRAMES
    0xA002, // 2b0
    0x0009, // 2b2
    0x0000, // 2b4
    0xAC03, // 2b6
    0xED00, // 2b8 player: mov #0,r13
    0xE23A, // 2ba colour: mov #58,r2
    0x02D7, // 2bc mul.l r13,r2
    0x021A, // 2be sts macl,r2
    0xD001, // 2c0 li r0,TOP
    0xA003, // 2c2
    0x0009, // 2c4
    0x0009, // 2c6
    0x0082, // 2c8
    0x0000, // 2ca
    0x320C, // 2cc add r0,r2
    0x6523, // 2ce mov r2,r5
    0x753A, // 2d0 add #58,r5
    0xD301, // 2d2 li r3,160
    0xA002, // 2d4
    0x0009, // 2d6
    0x00A0, // 2d8
    0x0000, // 2da
    0x331C, // 2dc add r1,r3
    0x6064, // 2de mov.b @r6+,r0
    0x640C, // 2e0 extu.b r0,r4
    0x4418, // 2e2 shll8 r4
    0x6064, // 2e4 mov.b @r6+,r0
    0x600C, // 2e6 extu.b r0,r0
    0x240B, // 2e8 or r0,r4
    0x4418, // 2ea shll8 r4
    0x6064, // 2ec mov.b @r6+,r0
    0x600C, // 2ee extu.b r0,r0
    0x240B, // 2f0 or r0,r4
    0xD001, // 2f2 li r0,0xFF000000
    0xA002, // 2f4
    0x0009, // 2f6
    0x0000, // 2f8
    0xFF00, // 2fa
    0x240B, // 2fc or r0,r4
    0x2F16, // 2fe mov.l r1,@-r15
    0xD001, // 300 call square
    0xA003, // 302
    0x0009, // 304
    0x0009, // 306
    0x04BE, // 308
    0x8C01, // 30a
    0x400B, // 30c
    0x0009, // 30e
    0x61F6, // 310 mov.l @r15+,r1
    0x7D01, // 312 add #1,r13
    0xE006, // 314 mov #6,r0
    0x3D00, // 316 cmp/eq r0,r13
    0x8BCF, // 318 bf colour
    0x762E, // 31a add #46,r6
    0xD001, // 31c li r0,160
    0xA003, // 31e
    0x0009, // 320
    0x0009, // 322
    0x00A0, // 324
    0x0000, // 326
    0x310C, // 328 add r0,r1
    0xD001, // 32a li r0,640
    0xA002, // 32c
    0x0009, // 32e
    0x0280, // 330
    0x0000, // 332
    0x3100, // 334 cmp/eq r0,r1
    0x8BBF, // 336 bf player
    0xD701, // 338 li r7,DATA+NOTHING
    0xA003, // 33a
    0x0009, // 33c
    0x0009, // 33e
    0x2280, // 340
    0xAC01, // 342
    0xD001, // 344 call shape
    0xA003, // 346
    0x0009, // 348
    0x0009, // 34a
    0x03F6, // 34c
    0x8C01, // 34e
    0x400B, // 350
    0x0009, // 352
    0xD201, // 354 li r2,0x80                   ; the shapes are there
    0xA003, // 356
    0x0009, // 358
    0x0009, // 35a
    0x0080, // 35c
    0x0000, // 35e
    0xD001, // 360 call wait
    0xA003, // 362
    0x0009, // 364
    0x0009, // 366
    0x03D0, // 368
    0x8C01, // 36a
    0x400B, // 36c
    0x0009, // 36e
    0xD101, // 370 li r1,0xA05F8014
    0xA003, // 372
    0x0009, // 374
    0x0009, // 376
    0x8014, // 378
    0xA05F, // 37a
    0xE0FF, // 37c mov #-1,r0
    0x2102, // 37e mov.l r0,@r1
    0xE204, // 380 mov #4,r2                    ; the picture is drawn
    0xD001, // 382 call wait
    0xA002, // 384
    0x0009, // 386
    0x03D0, // 388
    0x8C01, // 38a
    0x400B, // 38c
    0x0009, // 38e
    0xD001, // 390 call field
    0xA003, // 392
    0x0009, // 394
    0x0009, // 396
    0x03CC, // 398
    0x8C01, // 39a
    0x400B, // 39c
    0x0009, // 39e
    0xD001, // 3a0 li r0,DATA+STEP
    0xA003, // 3a2
    0x0009, // 3a4
    0x0009, // 3a6
    0x2000, // 3a8
    0xAC01, // 3aa
    0x6002, // 3ac mov.l @r0,r0
    0x3B0C, // 3ae add r0,r11
    0xD001, // 3b0 li r0,frame
    0xA003, // 3b2
    0x0009, // 3b4
    0x0009, // 3b6
    0x0202, // 3b8
    0x8C01, // 3ba
    0x402B, // 3bc jmp @r0
    0x0009, // 3be nop
    0x2122, // 3c0 wave: mov.l r2,@r1
    0x4310, // 3c2 dt r3
    0x8FFC, // 3c4 bf/s wave
    0x7104, // 3c6 add #4,r1
    0x000B, // 3c8 rts
    0x0009, // 3ca nop
    0xE208, // 3cc field: mov #8,r2             ; waits for the next picture
    0x2E22, // 3ce mov.l r2,@r14
    0x60E2, // 3d0 wait: mov.l @r14,r0          ; for the event r2, and forgets it
    0x2028, // 3d2 tst r2,r0
    0x89FC, // 3d4 bt wait
    0x000B, // 3d6 rts
    0x2E22, // 3d8 mov.l r2,@r14
    0xD001, // 3da send: li r0,0x1FFFFFFF       ; asks the devices what the list r4 says
    0xA002, // 3dc
    0x0009, // 3de
    0xFFFF, // 3e0
    0x1FFF, // 3e2
    0x2409, // 3e4 and r0,r4
    0x1C41, // 3e6 mov.l r4,@(4,r12)
    0xE001, // 3e8 mov #1,r0
    0x1C06, // 3ea mov.l r0,@(0x18,r12)
    0x50C6, // 3ec 1: mov.l @(0x18,r12),r0
    0xC801, // 3ee tst #1,r0
    0x8BFC, // 3f0 bf 1b
    0x000B, // 3f2 rts
    0x0009, // 3f4 nop
    0xE308, // 3f6 shape: mov #8,r3             ; eight words from r7 to the graphics chip
    0x6076, // 3f8 1: mov.l @r7+,r0
    0x2A02, // 3fa mov.l r0,@r10
    0x7A04, // 3fc add #4,r10
    0x4310, // 3fe dt r3
    0x8BFA, // 400 bf 1b
    0x60A3, // 402 mov r10,r0
    0x70E0, // 404 add #-32,r0
    0x0083, // 406 pref @r0
    0x000B, // 408 rts
    0x0009, // 40a nop
    0x4F22, // 40c drive: sts.l pr,@-r15        ; finds which disc is in the drive
    0xD401, // 40e li r4,ANSWER
    0xA002, // 410
    0x0009, // 412
    0x0800, // 414
    0xAC03, // 416
    0xE704, // 418 mov #4,r7                    ; what it does
    0xB047, // 41a bsr bios
    0x0009, // 41c nop
    0xD101, // 41e li r1,ANSWER
    0xA002, // 420
    0x0009, // 422
    0x0800, // 424
    0xAC03, // 426
    0x6012, // 428 mov.l @r1,r0
    0xD301, // 42a li r3,DISC
    0xA002, // 42c
    0x0009, // 42e
    0x0010, // 430
    0xAC03, // 432
    0xE2FF, // 434 mov #-1,r2
    0x70FF, // 436 add #-1,r0                   ; 0 when it starts, 6 when it is open, 7 without a disc
    0xE105, // 438 mov #5,r1
    0x3012, // 43a cmp/hs r1,r0
    0x891C, // 43c bt found
    0x6030, // 43e mov.b @r3,r0
    0x3020, // 440 cmp/eq r2,r0
    0x8B1A, // 442 bf known
    0xE418, // 444 mov #24,r4                   ; gets ready for a new disc
    0xE500, // 446 mov #0,r5
    0xB01A, // 448 bsr ask
    0x0009, // 44a nop
    0xE410, // 44c mov #16,r4                   ; reads its header
    0xD501, // 44e li r5,DATA+HEADER
    0xA002, // 450
    0x0009, // 452
    0x22A0, // 454
    0xAC01, // 456
    0xB012, // 458 bsr ask
    0x0009, // 45a nop
    0xD101, // 45c li r1,SECTOR+0x2B            ; the 1 of "GD-ROM1/2"
    0xA003, // 45e
    0x0009, // 460
    0x0009, // 462
    0x002B, // 464
    0xAC04, // 466
    0x6210, // 468 mov.b @r1,r2
    0x72CF, // 46a add #-'1',r2
    0xD301, // 46c li r3,DISC
    0xA003, // 46e
    0x0009, // 470
    0x0009, // 472
    0x0010, // 474
    0xAC03, // 476
    0x2320, // 478 found: mov.b r2,@r3
    0x4F26, // 47a known: lds.l @r15+,pr
    0x000B, // 47c rts
    0x0009, // 47e nop
    0x4F22, // 480 ask: sts.l pr,@-r15          ; the request r4 to the drive, with the words at r5
    0xE700, // 482 mov #0,r7
    0xB012, // 484 bsr bios
    0x0009, // 486 nop
    0x6D03, // 488 mov r0,r13
    0xE702, // 48a 1: mov #2,r7                 ; lets it work
    0xB00E, // 48c bsr bios
    0x0009, // 48e nop
    0x64D3, // 490 mov r13,r4
    0xD501, // 492 li r5,ANSWER
    0xA002, // 494
    0x0009, // 496
    0x0800, // 498
    0xAC03, // 49a
    0xE701, // 49c mov #1,r7                    ; has it ended?
    0xB005, // 49e bsr bios
    0x0009, // 4a0 nop
    0x8801, // 4a2 cmp/eq #1,r0
    0x89F1, // 4a4 bt 1b
    0x4F26, // 4a6 lds.l @r15+,pr
    0x000B, // 4a8 rts
    0x0009, // 4aa nop
    0xD001, // 4ac bios: li r0,0x8C0000BC       ; calls the function r7 of the console for the drive
    0xA003, // 4ae
    0x0009, // 4b0
    0x0009, // 4b2
    0x00BC, // 4b4
    0x8C00, // 4b6
    0x6002, // 4b8 mov.l @r0,r0
    0x402B, // 4ba jmp @r0
    0xE600, // 4bc mov #0,r6
    0x4F22, // 4be square: sts.l pr,@-r15       ; from (r1, r2) to (r3, r5) in the colour r4
    0xD001, // 4c0 li r0,0xE0000000
    0xA003, // 4c2
    0x0009, // 4c4
    0x0009, // 4c6
    0x0000, // 4c8
    0xE000, // 4ca
    0x2F36, // 4cc mov.l r3,@-r15
    0x2F56, // 4ce mov.l r5,@-r15
    0x6313, // 4d0 mov r1,r3
    0xB015, // 4d2 bsr corner
    0x0009, // 4d4 nop
    0x65F2, // 4d6 mov.l @r15,r5
    0x2F26, // 4d8 mov.l r2,@-r15
    0x6253, // 4da mov r5,r2
    0xB010, // 4dc bsr corner
    0x0009, // 4de nop
    0x62F6, // 4e0 mov.l @r15+,r2
    0x53F1, // 4e2 mov.l @(4,r15),r3
    0xB00C, // 4e4 bsr corner
    0x0009, // 4e6 nop
    0x62F2, // 4e8 mov.l @r15,r2
    0xD001, // 4ea li r0,0xF0000000
    0xA002, // 4ec
    0x0009, // 4ee
    0x0000, // 4f0
    0xF000, // 4f2
    0xB004, // 4f4 bsr corner
    0x0009, // 4f6 nop
    0x7F08, // 4f8 add #8,r15
    0x4F26, // 4fa lds.l @r15+,pr
    0x000B, // 4fc rts
    0x0009, // 4fe nop
    0x2A02, // 500 corner: mov.l r0,@r10
    0x435A, // 502 lds r3,fpul
    0xF02D, // 504 float fpul,fr0
    0x7A04, // 506 add #4,r10
    0xFA0A, // 508 fmov.s fr0,@r10
    0x425A, // 50a lds r2,fpul
    0xF02D, // 50c float fpul,fr0
    0x7A04, // 50e add #4,r10
    0xFA0A, // 510 fmov.s fr0,@r10
    0xF09D, // 512 fldi1 fr0
    0x7A04, // 514 add #4,r10
    0xFA0A, // 516 fmov.s fr0,@r10
    0xE500, // 518 mov #0,r5
    0x7A04, // 51a add #4,r10
    0x2A52, // 51c mov.l r5,@r10
    0x7A04, // 51e add #4,r10
    0x2A52, // 520 mov.l r5,@r10
    0x7A04, // 522 add #4,r10
    0x2A42, // 524 mov.l r4,@r10
    0x7A04, // 526 add #4,r10
    0x2A52, // 528 mov.l r5,@r10
    0x65A3, // 52a mov r10,r5
    0x75E4, // 52c add #-28,r5
    0x0583, // 52e pref @r5
    0x000B, // 530 rts
    0x7A04, // 532 add #4,r10
    0xD101, // 534 language: li r1,0xA021A003   ; the language in the flash memory, as a digit
    0xA003, // 536
    0x0009, // 538
    0x0009, // 53a
    0xA003, // 53c
    0xA021, // 53e
    0x6010, // 540 mov.b @r1,r0
    0x70D0, // 542 add #-'0',r0
    0xD101, // 544 li r1,0xAC030011           ; after the number of the disc
    0xA003, // 546
    0x0009, // 548
    0x0009, // 54a
    0x0011, // 54c
    0xAC03, // 54e
    0x2100, // 550 mov.b r0,@r1
    0xD001, // 552 li r0,bios
    0xA002, // 554
    0x0009, // 556
    0x04AC, // 558
    0x8C01, // 55a
    0x402B, // 55c jmp @r0
    0x0009, // 55e nop
];
