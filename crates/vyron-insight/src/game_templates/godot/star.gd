extends Area2D
## A star: when the player touches it, the score goes up and it moves.

var score := 0


func _ready() -> void:
	body_entered.connect(_on_body_entered)


func _on_body_entered(body: Node2D) -> void:
	if body.name != "Player":
		return
	score += 1
	get_parent().get_node("Score").text = "Stars: %d" % score
	position = Vector2(randf_range(60, 900), randf_range(260, 460))
