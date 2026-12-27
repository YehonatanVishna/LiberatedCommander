/*
 * win32_driver.c - Pure Win32 UI automation driver for LiberatedCommander E2E tests.
 *
 * Uses Win32 EnumWindows / PostMessageA / SetForegroundWindow inside the Proton prefix.
 * NEVER uses X11 / XTest.
 *
 * Compile (32-bit MinGW-w64):
 *   i686-w64-mingw32-gcc -O2 -Wall -o build/e2e/win32_driver.exe \
 *       tools/e2e/win32_driver.c -luser32 -lkernel32 -lpsapi
 */

#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <psapi.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <ctype.h>

typedef struct {
    HWND hwnd;
    DWORD pid;
    char title[256];
    int client_w;
    int client_h;
    char error_dialog[256];
} GameWindow;

static void find_error_dialog(DWORD target_pid, char *out, size_t out_sz);

static int str_icontains(const char *haystack, const char *needle) {
    if (!haystack || !needle || !*needle) return 0;
    size_t nlen = strlen(needle);
    for (const char *p = haystack; *p; ++p) {
        size_t i = 0;
        while (i < nlen && p[i] && tolower((unsigned char)p[i]) == tolower((unsigned char)needle[i])) {
            ++i;
        }
        if (i == nlen) return 1;
    }
    return 0;
}

static int str_ieq(const char *a, const char *b) {
    if (!a || !b) return 0;
    while (*a && *b) {
        if (tolower((unsigned char)*a) != tolower((unsigned char)*b)) return 0;
        ++a;
        ++b;
    }
    return *a == '\0' && *b == '\0';
}

static void get_exe_basename(DWORD pid, char *out, size_t out_sz) {
    out[0] = '\0';
    HANDLE h = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, FALSE, pid);
    if (!h) {
        h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
    }
    if (!h) return;

    char full[MAX_PATH] = {0};
    DWORD len = GetModuleBaseNameA(h, NULL, full, (DWORD)sizeof(full));
    if (len == 0) {
        DWORD sz = (DWORD)sizeof(full);
        if (QueryFullProcessImageNameA(h, 0, full, &sz)) {
            len = sz;
        }
    }
    CloseHandle(h);

    if (len > 0) {
        const char *slash = strrchr(full, '\\');
        const char *fslash = strrchr(full, '/');
        const char *base = full;
        if (slash && slash + 1 > base) base = slash + 1;
        if (fslash && fslash + 1 > base) base = fslash + 1;
        strncpy(out, base, out_sz - 1);
        out[out_sz - 1] = '\0';
    }
}

static BOOL CALLBACK enum_cb(HWND hwnd, LPARAM lparam) {
    GameWindow *found = (GameWindow *)lparam;
    if (!IsWindowVisible(hwnd)) return TRUE;

    RECT rc;
    if (!GetClientRect(hwnd, &rc)) return TRUE;
    int w = rc.right - rc.left;
    int h = rc.bottom - rc.top;
    if (w <= 0 || h <= 0) return TRUE;

    char title[256] = {0};
    GetWindowTextA(hwnd, title, (int)sizeof(title));

    DWORD pid = 0;
    GetWindowThreadProcessId(hwnd, &pid);

    char base[MAX_PATH] = {0};
    get_exe_basename(pid, base, sizeof(base));

    int match_exe = str_ieq(base, "liberatedcommander.exe");
    int match_title = str_icontains(title, "LiberatedCommander");

    /* Avoid matching Wine helper windows or tiny invisible surfaces */
    if ((match_exe || match_title) && w >= 100 && h >= 100) {
        found->hwnd = hwnd;
        found->pid = pid;
        strncpy(found->title, title, sizeof(found->title) - 1);
        found->title[sizeof(found->title) - 1] = '\0';
        found->client_w = w;
        found->client_h = h;
        return FALSE;
    }
    return TRUE;
}

typedef struct {
    DWORD target_pid;
    char found_title[256];
} ErrDlgSearch;

static BOOL CALLBACK err_dlg_cb(HWND hwnd, LPARAM lparam) {
    ErrDlgSearch *s = (ErrDlgSearch *)lparam;
    if (!IsWindowVisible(hwnd)) return TRUE;

    char cls[64] = {0};
    GetClassNameA(hwnd, cls, (int)sizeof(cls));
    char title[256] = {0};
    GetWindowTextA(hwnd, title, (int)sizeof(title));

    DWORD pid = 0;
    GetWindowThreadProcessId(hwnd, &pid);

    int is_dlg = (strcmp(cls, "#32770") == 0);
    int is_err_title = str_icontains(title, "Technical Difficulties")
                    || str_icontains(title, "Assertion")
                    || str_icontains(title, "Serious Error")
                    || str_icontains(title, "Error");

    if ((pid == s->target_pid && (is_dlg || is_err_title))
        || str_icontains(title, "Technical Difficulties")) {
        strncpy(s->found_title, title[0] ? title : "(modal dialog)", sizeof(s->found_title) - 1);
        s->found_title[sizeof(s->found_title) - 1] = '\0';
        return FALSE;
    }
    return TRUE;
}

static void find_error_dialog(DWORD target_pid, char *out, size_t out_sz) {
    out[0] = '\0';
    ErrDlgSearch s;
    memset(&s, 0, sizeof(s));
    s.target_pid = target_pid;
    EnumWindows(err_dlg_cb, (LPARAM)&s);
    if (s.found_title[0]) {
        strncpy(out, s.found_title, out_sz - 1);
        out[out_sz - 1] = '\0';
    }
}

static int find_game_window(GameWindow *out) {
    memset(out, 0, sizeof(*out));
    EnumWindows(enum_cb, (LPARAM)out);
    if (out->hwnd != NULL) {
        find_error_dialog(out->pid, out->error_dialog, sizeof(out->error_dialog));
    }
    return out->hwnd != NULL;
}

static void print_json_escaped(const char *s) {
    for (const char *p = s; *p; ++p) {
        unsigned char c = (unsigned char)*p;
        if (c == '\\') fputs("\\\\", stdout);
        else if (c == '"') fputs("\\\"", stdout);
        else if (c == '\n') fputs("\\n", stdout);
        else if (c == '\r') fputs("\\r", stdout);
        else if (c == '\t') fputs("\\t", stdout);
        else if (c < 0x20) printf("\\u%04x", c);
        else fputc(c, stdout);
    }
}

static void print_window_json(const GameWindow *gw) {
    printf("{\"hwnd\":\"0x%08lx\",\"pid\":%lu,\"title\":\"",
           (unsigned long)(uintptr_t)gw->hwnd,
           (unsigned long)gw->pid);
    print_json_escaped(gw->title);
    printf("\",\"client_w\":%d,\"client_h\":%d,\"error_dialog\":\"", gw->client_w, gw->client_h);
    print_json_escaped(gw->error_dialog);
    puts("\"}");
    fflush(stdout);
}

static int focus_window(HWND hwnd) {
    ShowWindow(hwnd, SW_RESTORE);
    BringWindowToTop(hwnd);
    SetForegroundWindow(hwnd);
    return 0;
}

static int do_move(HWND hwnd, int x, int y) {
    return PostMessageA(hwnd, WM_MOUSEMOVE, 0, MAKELPARAM(x, y)) ? 0 : 1;
}

static int do_click(HWND hwnd, int x, int y) {
    PostMessageA(hwnd, WM_MOUSEMOVE, 0, MAKELPARAM(x, y));
    Sleep(80);
    PostMessageA(hwnd, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(x, y));
    Sleep(80);
    PostMessageA(hwnd, WM_LBUTTONUP, 0, MAKELPARAM(x, y));
    return 0;
}

static int do_rclick(HWND hwnd, int x, int y) {
    PostMessageA(hwnd, WM_MOUSEMOVE, 0, MAKELPARAM(x, y));
    Sleep(80);
    PostMessageA(hwnd, WM_RBUTTONDOWN, MK_RBUTTON, MAKELPARAM(x, y));
    Sleep(80);
    PostMessageA(hwnd, WM_RBUTTONUP, 0, MAKELPARAM(x, y));
    return 0;
}

static int do_dblclick(HWND hwnd, int x, int y) {
    do_click(hwnd, x, y);
    Sleep(60);
    PostMessageA(hwnd, WM_LBUTTONDBLCLK, MK_LBUTTON, MAKELPARAM(x, y));
    Sleep(60);
    PostMessageA(hwnd, WM_LBUTTONUP, 0, MAKELPARAM(x, y));
    return 0;
}

static int do_drag(HWND hwnd, int x1, int y1, int x2, int y2) {
    PostMessageA(hwnd, WM_MOUSEMOVE, 0, MAKELPARAM(x1, y1));
    Sleep(60);
    PostMessageA(hwnd, WM_LBUTTONDOWN, MK_LBUTTON, MAKELPARAM(x1, y1));
    for (int i = 1; i <= 8; ++i) {
        int ix = x1 + (x2 - x1) * i / 8;
        int iy = y1 + (y2 - y1) * i / 8;
        Sleep(25);
        PostMessageA(hwnd, WM_MOUSEMOVE, MK_LBUTTON, MAKELPARAM(ix, iy));
    }
    Sleep(40);
    PostMessageA(hwnd, WM_LBUTTONUP, 0, MAKELPARAM(x2, y2));
    return 0;
}

static void send_vk(HWND hwnd, unsigned int vk, int keyup) {
    (void)hwnd;
    INPUT in;
    ZeroMemory(&in, sizeof(in));
    in.type = INPUT_KEYBOARD;
    in.ki.wVk = (WORD)(vk & 0xFF);
    in.ki.wScan = (WORD)MapVirtualKeyA(vk, MAPVK_VK_TO_VSC);
    in.ki.dwFlags = keyup ? KEYEVENTF_KEYUP : 0;
    SendInput(1, &in, sizeof(in));
}

static int do_key(HWND hwnd, unsigned int vk) {
    focus_window(hwnd);
    Sleep(80);
    send_vk(hwnd, vk, 0);
    Sleep(60);
    send_vk(hwnd, vk, 1);
    Sleep(40);
    return 0;
}

static int do_text(HWND hwnd, const char *text) {
    focus_window(hwnd);
    Sleep(80);
    for (const char *p = text; *p; ++p) {
        unsigned char ch = (unsigned char)*p;
        SHORT vks = VkKeyScanA(ch);
        if (vks == -1) {
            continue;
        }
        BYTE vk = (BYTE)(vks & 0xFF);
        BYTE shift = (vks & 0x100) ? 1 : 0;
        if (shift) send_vk(hwnd, VK_SHIFT, 0);
        send_vk(hwnd, vk, 0);
        Sleep(25);
        send_vk(hwnd, vk, 1);
        if (shift) send_vk(hwnd, VK_SHIFT, 1);
        Sleep(25);
    }
    return 0;
}

static int exec_single(int argc, char **argv) {
    if (argc < 1) return 2;
    const char *cmd = argv[0];

    if (strcmp(cmd, "sleep") == 0) {
        if (argc < 2) return 2;
        Sleep((DWORD)strtoul(argv[1], NULL, 10));
        return 0;
    }

    if (strcmp(cmd, "wait") == 0) {
        DWORD timeout_ms = (argc >= 2) ? (DWORD)strtoul(argv[1], NULL, 10) : 30000u;
        DWORD start = GetTickCount();
        GameWindow gw;
        while (1) {
            if (find_game_window(&gw)) {
                print_window_json(&gw);
                return 0;
            }
            if ((DWORD)(GetTickCount() - start) >= timeout_ms) {
                fprintf(stderr, "win32_driver: timeout waiting for LiberatedCommander window (%lums)\n",
                        (unsigned long)timeout_ms);
                return 1;
            }
            Sleep(250);
        }
    }

    GameWindow gw;
    if (!find_game_window(&gw)) {
        fprintf(stderr, "win32_driver: game window not found for command '%s'\n", cmd);
        return 1;
    }

    if (strcmp(cmd, "status") == 0) {
        print_window_json(&gw);
        return 0;
    } else if (strcmp(cmd, "focus") == 0) {
        return focus_window(gw.hwnd);
    } else if (strcmp(cmd, "move") == 0 && argc >= 3) {
        return do_move(gw.hwnd, atoi(argv[1]), atoi(argv[2]));
    } else if (strcmp(cmd, "click") == 0 && argc >= 3) {
        return do_click(gw.hwnd, atoi(argv[1]), atoi(argv[2]));
    } else if (strcmp(cmd, "rclick") == 0 && argc >= 3) {
        return do_rclick(gw.hwnd, atoi(argv[1]), atoi(argv[2]));
    } else if (strcmp(cmd, "dblclick") == 0 && argc >= 3) {
        return do_dblclick(gw.hwnd, atoi(argv[1]), atoi(argv[2]));
    } else if (strcmp(cmd, "drag") == 0 && argc >= 5) {
        return do_drag(gw.hwnd, atoi(argv[1]), atoi(argv[2]), atoi(argv[3]), atoi(argv[4]));
    } else if (strcmp(cmd, "key") == 0 && argc >= 2) {
        unsigned int vk = (unsigned int)strtoul(argv[1], NULL, 0);
        return do_key(gw.hwnd, vk);
    } else if (strcmp(cmd, "text") == 0 && argc >= 2) {
        return do_text(gw.hwnd, argv[1]);
    }

    fprintf(stderr, "win32_driver: invalid command or args: '%s'\n", cmd);
    return 2;
}

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr, "Usage: win32_driver.exe <wait|status|focus|move|click|rclick|dblclick|drag|key|text|sleep|batch> [args...]\n");
        return 2;
    }

    if (strcmp(argv[1], "batch") == 0) {
        int i = 2;
        while (i < argc) {
            int j = i;
            while (j < argc && strcmp(argv[j], "--") != 0) {
                ++j;
            }
            if (j > i) {
                int rc = exec_single(j - i, argv + i);
                if (rc != 0) return rc;
            }
            i = j + 1;
        }
        return 0;
    }

    return exec_single(argc - 1, argv + 1);
}
