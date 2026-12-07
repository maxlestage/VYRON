"""{name}: run with the arrows, jump with Space, catch the stars.

Install with `pip install -r requirements.txt`, then run `python3 main.py`.
"""

import random

import pygame

GRAVITY, SPEED, JUMP = 1300, 280, -520
WIDTH, HEIGHT = 960, 540
FLOOR = HEIGHT - 40


def main() -> None:
    pygame.init()
    screen = pygame.display.set_mode((WIDTH, HEIGHT))
    pygame.display.set_caption("{name}")
    clock = pygame.time.Clock()
    font = pygame.font.Font(None, 40)
    player = pygame.Rect(144, FLOOR - 48, 32, 48)
    y, vy = float(player.y), 0.0
    star = pygame.Vector2(560, 380)
    score = 0
    running = True
    while running:
        dt = clock.tick(60) / 1000
        for event in pygame.event.get():
            if event.type == pygame.QUIT:
                running = False
            elif event.type == pygame.KEYDOWN and event.key == pygame.K_SPACE:
                if player.bottom >= FLOOR:
                    vy = JUMP
        keys = pygame.key.get_pressed()
        player.x += int((keys[pygame.K_RIGHT] - keys[pygame.K_LEFT]) * SPEED * dt)
        player.clamp_ip(screen.get_rect())
        vy += GRAVITY * dt
        y = min(y + vy * dt, FLOOR - player.height)
        if y == FLOOR - player.height:
            vy = 0.0
        player.y = int(y)
        if player.collidepoint(star):
            score += 1
            star.update(random.randint(60, WIDTH - 60), random.randint(FLOOR - 260, FLOOR - 60))

        screen.fill((18, 22, 30))
        pygame.draw.rect(screen, (51, 61, 77), (0, FLOOR, WIDTH, 40))
        pygame.draw.rect(screen, (92, 184, 255), player)
        pygame.draw.circle(screen, (255, 214, 77), star, 12)
        screen.blit(font.render(f"Stars: {score}", True, (255, 255, 255)), (16, 12))
        pygame.display.flip()
    pygame.quit()


if __name__ == "__main__":
    main()
