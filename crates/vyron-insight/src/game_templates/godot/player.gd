extends CharacterBody2D
## The player: runs with the arrows, jumps with Space or Enter.

const SPEED := 280.0
const JUMP := -520.0
const GRAVITY := 1300.0


func _physics_process(delta: float) -> void:
	if not is_on_floor():
		velocity.y += GRAVITY * delta
	if Input.is_action_just_pressed("ui_accept") and is_on_floor():
		velocity.y = JUMP
	velocity.x = Input.get_axis("ui_left", "ui_right") * SPEED
	move_and_slide()
