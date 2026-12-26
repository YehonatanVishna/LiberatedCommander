.global __except_list
.equ __except_list, 0

.text
.global "??2@YAPAXI@Z"
"??2@YAPAXI@Z":
    jmp _msvc_op_new

.global "??3@YAXPAX@Z"
"??3@YAXPAX@Z":
    jmp _msvc_op_delete

.global "??_M@YGXPAXIHP6EX0@Z@Z"
"??_M@YGXPAXIHP6EX0@Z@Z":
    jmp _msvc_eh_vec_dtor@16

.global "??_L@YGXPAXIHP6EX0@Z1@Z"
"??_L@YGXPAXIHP6EX0@Z1@Z":
    jmp _msvc_eh_vec_ctor@20

.global __alloca_probe
__alloca_probe:
    jmp ___chkstk

.global __aullshr
__aullshr:
    cmpb $64, %cl
    jae 2f
    cmpb $32, %cl
    jae 1f
    shrdl %cl, %edx, %eax
    shrl %cl, %edx
    ret
1:
    movl %edx, %eax
    xorl %edx, %edx
    andb $31, %cl
    shrl %cl, %eax
    ret
2:
    xorl %eax, %eax
    xorl %edx, %edx
    ret
