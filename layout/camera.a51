; Our own program for the optical sensor, for pictures instead of tracking. tools/camera.c assembles it.
;
; The sensor's ROM runs exactly as it does without an uploaded program: the same init calls, its own
; interrupt hooks and main loop, and its built-in frame capture. On top of that the program adds a
; register map:
;   0x12 write   the ROM's capture handler, then the register map is switched on again
;   0x50 write   rewinds to the frame at 0xC006 and stages its first 15 bytes
;   0x50 read    sends the staged 15 bytes (the first one, then the 14-byte SPI FIFO), stages the next
; Frames are written from 0xC006, so everything of ours sits above the largest one, which ends at
; 0xC5A8. Only the header at 0xC006 is overwritten by the first capture, and the ROM reads it just
; once, at the start.

ROM_MAIN    EQU 03D0h        ; ROM main loop
ROM_HOOKS   EQU 09A4h        ; ROM: highest register 0x6F, default interrupt hooks into IRAM 0x52
ROM_CAPTURE EQU 0A0Dh        ; ROM write handler of register 0x12
ROM_CONFIG2 EQU 2206h        ; ROM write handler of register 0x10 (Config2), value in 0x73
CFG         EQU 83F2h        ; in XRAM that the ROM does not use: Config2, kept across a soft restart

        ORG 0C006h
        DB 0Ah, 00h           ; program revision, read back as SROM ID 0x0A
        DW START          ; the ROM jumps here after a successful upload

        ORG 0C5B0h              ; the first address above the largest frame, 38 x 38
MAP:    DB 0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0          ; 0x00-0x0F: ROM defaults
        DB 0,0,1,0,0,0,0,0,0,0,0,0,0,0,0,0          ; 0x10-0x1F: 0x12 capture wrapper
        DB 0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0          ; 0x20-0x2F
        DB 0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0          ; 0x30-0x3F
        DB 0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0          ; 0x40-0x4F
        DB 2,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0          ; 0x50-0x5F: 0x50 frame bursts
        DB 0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0          ; 0x60-0x6F
READS:  DW 2D48h, FRAME          ; what reading a register with a number above runs: 1, then 2
WRITES: DW CAPTURE, REWIND       ; and writing it

; The ROM soft-restarts through START after every frame readout. Its init sets Config2 back to
; the power-on 0x20, which enables rest mode, and the rest-mode sequence ends in a program check
; that fails once frames have overwritten the program area: the ROM then drops the program. So
; START keeps the Config2 the host wrote (IRAM 0x8F) and applies it again after the init.
START:  CLR EA
        MOV SP, #0CDh
        MOV R0, #8Fh
        MOV A, @R0
        MOV DPTR, #CFG
        MOVX @DPTR, A
        MOV 84h, #1Fh
        MOV 50h, #LOW(START)   ; soft resets come back here
        MOV 51h, #HIGH(START)
        MOV 4Eh, #LOW(ROM_MAIN) ; the ROM's main loop runs after every interrupt
        MOV 4Fh, #HIGH(ROM_MAIN)
        CLR A
        MOV 0B5h, A
        MOV DPTR, #800Ch
        MOVX @DPTR, A
        LCALL ROM_HOOKS
        ACALL MAPON
        LCALL 0483h            ; the ROM's own init sequence, as at 0x03AC
        LCALL 0005h
        LCALL 0577h
        LCALL 050Bh
        MOV R0, #80h
        MOV A, @R0
        ANL A, #3Fh
        MOV @R0, A
        MOV 70h, #1Fh
        LCALL 0ABAh
        MOV DPTR, #CFG         ; Config2 as the host left it, through the ROM's own handler
        MOVX A, @DPTR
        ANL A, #0FEh           ; bit 0 would start the ROM's error path
        MOV 73h, A
        LCALL ROM_CONFIG2
        CLR IE0
        CLR IE1
        CLR A
        MOV 91h, A
        MOV 92h, #06h
        MOV 0F1h, A
        MOV 84h, A
        SETB EA
        LJMP ROM_MAIN

MAPON:  MOV 46h, #HIGH(MAP)    ; register map and handler tables used by the ROM dispatcher
        MOV 47h, #LOW(MAP)
        MOV 4Ah, #HIGH(READS)
        MOV 4Bh, #LOW(READS)
        MOV 4Ch, #HIGH(WRITES)
        MOV 4Dh, #LOW(WRITES)
        MOV R0, #80h
        MOV A, @R0
        ORL A, #01h            ; use the map
        MOV @R0, A
        RET

; The ROM capture handler resets the soft-restart address (IRAM 0x50:0x51) to the ROM's 0x03A1,
; which re-enters a program through its entry word at 0xC008. The frame overwrites that word with
; pixels, so the restart after the readout would jump to an address made of two pixel values.
; Point the soft restart straight at START instead.
CAPTURE:
        LCALL ROM_CAPTURE     ; switches the map off and installs default hooks
        MOV 50h, #LOW(START)
        MOV 51h, #HIGH(START)
        SJMP MAPON

; The SPI block sends what was staged before a transaction starts. Writing 0x50 stages the first
; 15 bytes, and each 0x50 read sends them while its handler stages the next 15. The pointer is
; the ROM's own frame pointer, IRAM 0x61:0x62, so the ROM's capture logic sees the frame consumed
; exactly as after its own 0x64 readout, and re-arms the next capture the same way.
REWIND: MOV 61h, #0C0h         ; write 0x50: rewind to the frame and stage its first bytes
        MOV 62h, #06h
FRAME:  MOV DPH, 61h           ; read 0x50: stage the next 15 frame bytes, advance the pointer
        MOV DPL, 62h
        CLR A
        MOVC A, @A+DPTR
        MOV 0F3h, A            ; first byte goes out directly
        INC DPTR
        MOV R5, #14
FIFO:   CLR A
        MOVC A, @A+DPTR
        MOV 0F4h, A            ; the rest through the burst FIFO
        INC DPTR
        DJNZ R5, FIFO
        MOV 61h, DPH
        MOV 62h, DPL
        MOV R0, #8Ah           ; as the ROM's 0x64 readout does for every byte
        MOV A, @R0
        ANL A, #0FEh
        MOV @R0, A
        SETB C                 ; past the last frame byte (IRAM 0x65:0x66)?
        MOV A, 62h
        SUBB A, 66h
        MOV A, 61h
        SUBB A, 65h
        JC STAGED
        MOV R0, #90h           ; then mark the frame consumed, as the ROM's readout does at its
        MOV A, @R0             ; end, so the next exposure starts now and not at the next trigger
        JNB ACC.6, STAGED
        ORL A, #80h
        MOV @R0, A
        MOV R0, #80h
        MOV A, @R0
        ORL A, #40h
        MOV @R0, A
STAGED: SETB 0Ah               ; the dispatcher must not overwrite 0xF3
        RET
