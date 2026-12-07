// {name}: run with the arrows, jump with Space, catch the stars.
import Phaser from "phaser";

class Play extends Phaser.Scene {
  create() {
    const { width, height } = this.scale;
    this.floor = this.add.rectangle(width / 2, height - 20, width, 40, 0x333d4d);
    this.physics.add.existing(this.floor, true);
    this.player = this.add.rectangle(160, 400, 32, 48, 0x5cb8ff);
    this.physics.add.existing(this.player);
    this.player.body.setCollideWorldBounds(true);
    this.physics.add.collider(this.player, this.floor);
    this.star = this.add.star(560, 380, 5, 7, 14, 0xffd64d);
    this.physics.add.existing(this.star, true);
    this.score = 0;
    this.label = this.add.text(16, 12, "Stars: 0", { fontSize: "28px", color: "#ffffff" });
    this.physics.add.overlap(this.player, this.star, () => this.catchStar());
    this.keys = this.input.keyboard.createCursorKeys();
  }

  catchStar() {
    const { width, height } = this.scale;
    this.score += 1;
    this.label.setText(`Stars: ${this.score}`);
    this.star.setPosition(
      Phaser.Math.Between(60, width - 60),
      Phaser.Math.Between(height - 300, height - 100),
    );
    this.star.body.updateFromGameObject();
  }

  update() {
    const body = this.player.body;
    body.setVelocityX((this.keys.right.isDown ? 280 : 0) - (this.keys.left.isDown ? 280 : 0));
    if (Phaser.Input.Keyboard.JustDown(this.keys.space) && body.blocked.down) {
      body.setVelocityY(-520);
    }
    this.star.rotation += 0.02;
  }
}

new Phaser.Game({
  type: Phaser.AUTO,
  width: 960,
  height: 540,
  backgroundColor: "#12161e",
  physics: { default: "arcade", arcade: { gravity: { y: 1300 } } },
  scene: Play,
});
