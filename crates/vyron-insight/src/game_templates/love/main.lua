-- {name}: run with the arrows, jump with Space, catch the stars.

local GRAVITY, SPEED, JUMP = 1300, 280, -520
local player, star, score

function love.load()
  player = { x = 160, y = 400, vy = 0 }
  star = { x = 560, y = 380 }
  score = 0
end

local function floor()
  return love.graphics.getHeight() - 40
end

function love.keypressed(key)
  if key == "space" and player.y + 24 >= floor() then
    player.vy = JUMP
  end
end

function love.update(dt)
  local dx = 0
  if love.keyboard.isDown("left") then dx = dx - SPEED end
  if love.keyboard.isDown("right") then dx = dx + SPEED end
  player.x = math.max(16, math.min(love.graphics.getWidth() - 16, player.x + dx * dt))
  player.vy = player.vy + GRAVITY * dt
  player.y = player.y + player.vy * dt
  if player.y + 24 > floor() then
    player.y = floor() - 24
    player.vy = 0
  end
  if math.abs(player.x - star.x) < 30 and math.abs(player.y - star.y) < 36 then
    score = score + 1
    star.x = love.math.random(60, love.graphics.getWidth() - 60)
    star.y = love.math.random(floor() - 260, floor() - 60)
  end
end

function love.draw()
  love.graphics.clear(0.07, 0.09, 0.12)
  love.graphics.setColor(0.2, 0.24, 0.3)
  love.graphics.rectangle("fill", 0, floor(), love.graphics.getWidth(), 40)
  love.graphics.setColor(0.36, 0.72, 1)
  love.graphics.rectangle("fill", player.x - 16, player.y - 24, 32, 48)
  love.graphics.setColor(1, 0.84, 0.3)
  love.graphics.circle("fill", star.x, star.y, 12, 5)
  love.graphics.setColor(1, 1, 1)
  love.graphics.print("Stars: " .. score, 16, 12, 0, 2, 2)
end
