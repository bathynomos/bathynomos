/* The test game of the player's computer; README.md says what it does. */

#include <SDL2/SDL.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>

/* The tone of the other test games: a square wave of 109 samples, 440 Hz. */
#define SAMPLE_RATE 48000
#define CYCLE_SAMPLES 109
#define LOUDNESS 4000

/* The buttons that have a square, from the left, and the colour of each. */
static const struct {
	SDL_GameControllerButton button;
	SDL_Color colour;
} squares[] = {
	{SDL_CONTROLLER_BUTTON_A, {0x00, 0xc0, 0x00, 0xff}},
	{SDL_CONTROLLER_BUTTON_B, {0xc0, 0x00, 0x00, 0xff}},
	{SDL_CONTROLLER_BUTTON_X, {0x00, 0x00, 0xc0, 0xff}},
	{SDL_CONTROLLER_BUTTON_Y, {0xc0, 0xc0, 0x00, 0xff}},
	{SDL_CONTROLLER_BUTTON_LEFTSHOULDER, {0x80, 0x80, 0x80, 0xff}},
	{SDL_CONTROLLER_BUTTON_RIGHTSHOULDER, {0x80, 0x80, 0x80, 0xff}},
	{SDL_CONTROLLER_BUTTON_DPAD_UP, {0xc0, 0x00, 0xc0, 0xff}},
	{SDL_CONTROLLER_BUTTON_DPAD_DOWN, {0xc0, 0x00, 0xc0, 0xff}},
	{SDL_CONTROLLER_BUTTON_DPAD_LEFT, {0x00, 0xc0, 0xc0, 0xff}},
	{SDL_CONTROLLER_BUTTON_DPAD_RIGHT, {0x00, 0xc0, 0xc0, 0xff}},
};
#define SQUARES ((int)SDL_arraysize(squares))

/* The band over the picture, which changes every second. */
static const SDL_Color bands[] = {
	{0xc0, 0x40, 0x00, 0xff},
	{0x00, 0x80, 0xc0, 0xff},
};

static FILE *record;
static SDL_GameController *controller;

static void fail(const char *what)
{
	fprintf(stderr, "%s: %s\n", what, SDL_GetError());
	exit(EXIT_FAILURE);
}

static void tell(const char *event)
{
	if (fprintf(record, "%s\n", event) < 0 || fflush(record) != 0) {
		perror("cannot write the record");
		exit(EXIT_FAILURE);
	}
}

static void play_tone(void *unused, Uint8 *bytes, int length)
{
	static int played;
	Sint16 *samples = (Sint16 *)bytes;

	(void)unused;
	for (int i = 0; i < length / (int)sizeof(*samples); i++) {
		samples[i] = played < CYCLE_SAMPLES / 2 ? LOUDNESS : -LOUDNESS;
		played = (played + 1) % CYCLE_SAMPLES;
	}
}

/* Plays while there is a controller, as many games do. */
static void follow_controllers(SDL_AudioDeviceID sound, const SDL_Event *event)
{
	if (event->type == SDL_CONTROLLERDEVICEADDED && !controller) {
		controller = SDL_GameControllerOpen(event->cdevice.which);
		if (!controller)
			fail("cannot open the controller");
		tell("controller connected");
	} else if (event->type == SDL_CONTROLLERDEVICEREMOVED && controller &&
		   event->cdevice.which ==
			   SDL_JoystickInstanceID(SDL_GameControllerGetJoystick(controller))) {
		SDL_GameControllerClose(controller);
		controller = NULL;
		tell("controller gone");
	}
	SDL_PauseAudioDevice(sound, controller == NULL);
}

static void fill(SDL_Renderer *renderer, SDL_Color colour, SDL_Rect area)
{
	SDL_SetRenderDrawColor(renderer, colour.r, colour.g, colour.b, colour.a);
	SDL_RenderFillRect(renderer, &area);
}

static void draw(SDL_Renderer *renderer, unsigned seconds)
{
	int width, height;

	SDL_GetRendererOutputSize(renderer, &width, &height);
	SDL_SetRenderDrawColor(renderer, 0, 0, 0, 0xff);
	SDL_RenderClear(renderer);
	if (controller) {
		fill(renderer, bands[seconds % SDL_arraysize(bands)],
		     (SDL_Rect){0, 0, width, height / 10});
		for (int i = 0; i < SQUARES; i++)
			if (SDL_GameControllerGetButton(controller, squares[i].button))
				fill(renderer, squares[i].colour,
				     (SDL_Rect){i * width / SQUARES, height * 8 / 10,
						width / SQUARES, height / 10});
	}
	SDL_RenderPresent(renderer);
}

int main(int argc, char **argv)
{
	SDL_AudioSpec tone = {
		.freq = SAMPLE_RATE,
		.format = AUDIO_S16SYS,
		.channels = 1,
		.samples = 512,
		.callback = play_tone,
	};
	SDL_AudioDeviceID sound;
	SDL_DisplayMode screen;
	SDL_Window *window;
	SDL_Renderer *renderer;
	Uint64 last;
	Uint64 played = 0;
	bool open = true;

	if (argc != 2) {
		fprintf(stderr, "usage: %s <record>\n", argv[0]);
		return EXIT_FAILURE;
	}
	record = fopen(argv[1], "a");
	if (!record) {
		perror(argv[1]);
		return EXIT_FAILURE;
	}
	if (SDL_Init(SDL_INIT_VIDEO | SDL_INIT_AUDIO | SDL_INIT_GAMECONTROLLER) != 0)
		fail("cannot start SDL");
	/* No window manager is there to make a window fill the screen. */
	if (SDL_GetDesktopDisplayMode(0, &screen) != 0)
		fail("no screen");
	window = SDL_CreateWindow("Test game", 0, 0, screen.w, screen.h, SDL_WINDOW_BORDERLESS);
	renderer = SDL_CreateRenderer(window, -1, SDL_RENDERER_SOFTWARE);
	if (!renderer)
		fail("cannot draw");
	SDL_ShowCursor(SDL_DISABLE);
	sound = SDL_OpenAudioDevice(NULL, 0, &tone, NULL, 0);
	if (!sound)
		fail("no sound");
	tell("started");

	last = SDL_GetTicks64();
	while (open) {
		SDL_Event event;
		Uint64 now = SDL_GetTicks64();

		if (controller) {
			if ((played + now - last) / 1000 > played / 1000)
				tell("second");
			played += now - last;
		}
		last = now;
		draw(renderer, (unsigned)(played / 1000));
		if (!SDL_WaitEventTimeout(&event, 1000 / 60))
			continue;
		do {
			if (event.type == SDL_QUIT)
				open = false;
			else if (event.type == SDL_CONTROLLERBUTTONDOWN)
				tell("press");
			else
				follow_controllers(sound, &event);
		} while (SDL_PollEvent(&event));
	}
	tell("closed");
	SDL_Quit();
	return EXIT_SUCCESS;
}
