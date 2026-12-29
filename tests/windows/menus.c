/* A menu as old games made them; README.md says what it does. */

#define COBJMACROS
#define INITGUID

#include <stdio.h>
#include <windows.h>
#include <ddraw.h>

#define WIDTH 640
#define HEIGHT 480

#define MENU_X 200
#define MENU_Y 120
#define MENU_WIDTH 240
#define MENU_HEIGHT 200

#define ORANGE 0xff8000
#define BLUE 0x0040ff

static HWND painted;
static BOOL marked;

/* Leaves its background to others, as the window of a menu does. */
static LRESULT CALLBACK window_proc(HWND window, UINT message, WPARAM wparam, LPARAM lparam)
{
	PAINTSTRUCT paint;

	switch (message) {
	case WM_ERASEBKGND:
		return 0;
	case WM_PAINT:
		BeginPaint(window, &paint);
		painted = window;
		marked = paint.fErase;
		EndPaint(window, &paint);
		return 0;
	default:
		return DefWindowProcW(window, message, wparam, lparam);
	}
}

static void handle_messages(void)
{
	MSG message;

	while (PeekMessageW(&message, NULL, 0, 0, PM_REMOVE))
		DispatchMessageW(&message);
}

static HWND open_window(HWND owner, int x, int y, int width, int height)
{
	HWND window = CreateWindowW(L"bathynomos-menus", L"BathynomOS Test", WS_POPUP | WS_VISIBLE, x, y, width, height,
			owner, NULL, GetModuleHandleW(NULL), NULL);

	handle_messages();
	return window;
}

static IDirectDrawSurface7 *take_screen(HWND window)
{
	DDSURFACEDESC2 description = {
		.dwSize = sizeof(description),
		.dwFlags = DDSD_CAPS,
		.ddsCaps = { .dwCaps = DDSCAPS_PRIMARYSURFACE },
	};
	IDirectDrawSurface7 *screen;
	IDirectDraw7 *draw;

	if (FAILED(DirectDrawCreateEx(NULL, (void **)&draw, &IID_IDirectDraw7, NULL))
			|| FAILED(IDirectDraw7_SetCooperativeLevel(draw, window, DDSCL_EXCLUSIVE | DDSCL_FULLSCREEN))
			|| FAILED(IDirectDraw7_SetDisplayMode(draw, WIDTH, HEIGHT, 32, 0, 0))
			|| FAILED(IDirectDraw7_CreateSurface(draw, &description, &screen, NULL)))
		return NULL;
	return screen;
}

static void fill(IDirectDrawSurface7 *screen, DWORD colour, int left, int top, int right, int bottom)
{
	DDBLTFX effects = { .dwSize = sizeof(effects), .dwFillColor = colour };
	RECT area = { left, top, right, bottom };

	IDirectDrawSurface7_Blt(screen, &area, NULL, NULL, DDBLT_COLORFILL | DDBLT_WAIT, &effects);
}

/* Takes the whole picture and gives it back as it is. */
static void hold(IDirectDrawSurface7 *screen)
{
	DDSURFACEDESC2 description = { .dwSize = sizeof(description) };

	if (SUCCEEDED(IDirectDrawSurface7_Lock(screen, NULL, &description, DDLOCK_WAIT, NULL)))
		IDirectDrawSurface7_Unlock(screen, NULL);
}

static BOOL shows(HWND window, int x, int y, DWORD colour)
{
	HDC dc = GetDC(window);
	COLORREF pixel = GetPixel(dc, x, y);

	ReleaseDC(window, dc);
	return pixel == RGB(colour >> 16, colour >> 8 & 0xff, colour & 0xff);
}

static void draw_with_gdi(HWND window, int x, int y, DWORD colour)
{
	HDC dc = GetDC(window);

	SetPixel(dc, x, y, RGB(colour >> 16, colour >> 8 & 0xff, colour & 0xff));
	ReleaseDC(window, dc);
}

/* What goes wrong, or "right". */
static const char *check_menus(void)
{
	IDirectDrawSurface7 *screen;
	HWND game, menu;

	game = open_window(NULL, 0, 0, WIDTH, HEIGHT);
	screen = take_screen(game);
	if (!screen)
		return "no full-screen picture";
	fill(screen, ORANGE, 0, 0, WIDTH, HEIGHT);
	menu = open_window(game, MENU_X, MENU_Y, MENU_WIDTH, MENU_HEIGHT);

	fill(screen, BLUE, MENU_X + 10, MENU_Y + 20, MENU_X + 30, MENU_Y + 40);
	if (!shows(menu, 10, 20, BLUE) || !shows(menu, 29, 39, BLUE))
		return "what is drawn to the picture does not show in the menu";
	if (!shows(menu, 9, 19, ORANGE) || !shows(menu, 30, 40, ORANGE))
		return "the picture does not show in the menu";

	handle_messages();
	draw_with_gdi(menu, 100, 100, BLUE);
	hold(screen);
	if (!shows(menu, 100, 100, BLUE))
		return "the picture hides what the menu drew";

	/* The same menu, opened again. */
	ShowWindow(menu, SW_HIDE);
	fill(screen, ORANGE, 0, 0, 1, 1);
	ShowWindow(menu, SW_SHOW);
	handle_messages();
	fill(screen, BLUE, MENU_X + 50, MENU_Y + 50, MENU_X + 60, MENU_Y + 60);
	if (!shows(menu, 50, 50, BLUE) || !shows(menu, 150, 150, ORANGE))
		return "the picture does not show in a menu that is opened again";

	marked = FALSE;
	InvalidateRect(menu, NULL, FALSE);
	UpdateWindow(menu);
	if (!marked)
		return "the menu is not told that nothing erased it";

	painted = NULL;
	DestroyWindow(menu);
	fill(screen, ORANGE, 0, 0, 1, 1);
	handle_messages();
	if (painted != game)
		return "what the menu covered is not painted again";
	return "right";
}

int WINAPI wWinMain(HINSTANCE instance, HINSTANCE previous, PWSTR arguments, int show)
{
	WNDCLASSW class = {
		.lpfnWndProc = window_proc,
		.hInstance = instance,
		.lpszClassName = L"bathynomos-menus",
	};
	const char *result;
	FILE *file;

	(void)previous;
	(void)arguments;
	(void)show;
	RegisterClassW(&class);
	result = check_menus();
	file = fopen("menus.part", "w");
	if (!file)
		return 1;
	fputs(result, file);
	fclose(file);
	return !MoveFileW(L"menus.part", L"menus");
}
