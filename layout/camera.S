// Our own sensor program for the pictures, camera.a51.
.section .rodata.camera, "a", %progbits
.global camera_program
camera_program:
.incbin "camera.bin" // the Makefile builds it with tools/camera.c
