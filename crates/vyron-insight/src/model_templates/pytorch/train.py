"""A small neural network trained with PyTorch, from scratch.

    pip install -r requirements.txt
    python train.py

The metrics of each epoch go to runs/{name}/metrics.csv (VYRON's Model Studio
draws them) and the weights to {name}.safetensors, which load without running
any code (unlike a pickle).
"""

import csv
import os

import torch
from safetensors.torch import save_file
from torch import nn
from torch.utils.data import DataLoader, TensorDataset, random_split

torch.manual_seed(0)
DEVICE = "cuda" if torch.cuda.is_available() else "mps" if torch.backends.mps.is_available() else "cpu"


class Net(nn.Module):
    def __init__(self, inputs: int, hidden: int, classes: int) -> None:
        super().__init__()
        self.layers = nn.Sequential(
            nn.Linear(inputs, hidden),
            nn.ReLU(),
            nn.Dropout(0.1),
            nn.Linear(hidden, hidden),
            nn.ReLU(),
            nn.Linear(hidden, classes),
        )

    def forward(self, x: torch.Tensor) -> torch.Tensor:
        return self.layers(x)


def data() -> tuple[TensorDataset, TensorDataset]:
    """Two noisy spirals: replace with your own tensors."""
    n = 2000
    t = torch.rand(n) * 4 * torch.pi
    label = torch.randint(0, 2, (n,))
    r = t / (4 * torch.pi)
    angle = t + label * torch.pi
    x = torch.stack([r * torch.cos(angle), r * torch.sin(angle)], dim=1)
    x += 0.02 * torch.randn_like(x)
    full = TensorDataset(x, label)
    train, valid = random_split(full, [0.8, 0.2])
    return train, valid


def main() -> None:
    train, valid = data()
    train_loader = DataLoader(train, batch_size=64, shuffle=True)
    valid_loader = DataLoader(valid, batch_size=256)
    model = Net(2, 64, 2).to(DEVICE)
    optimizer = torch.optim.AdamW(model.parameters(), lr=3e-3, weight_decay=1e-4)
    loss_fn = nn.CrossEntropyLoss()

    os.makedirs("runs/{name}", exist_ok=True)
    with open("runs/{name}/metrics.csv", "w", newline="") as f:
        log = csv.writer(f)
        log.writerow(["epoch", "train_loss", "val_loss", "val_accuracy"])
        best = float("inf")
        for epoch in range(1, 61):
            model.train()
            total = 0.0
            for x, y in train_loader:
                x, y = x.to(DEVICE), y.to(DEVICE)
                optimizer.zero_grad()
                loss = loss_fn(model(x), y)
                loss.backward()
                optimizer.step()
                total += loss.item() * len(x)
            train_loss = total / len(train)

            model.eval()
            total, right = 0.0, 0
            with torch.no_grad():
                for x, y in valid_loader:
                    x, y = x.to(DEVICE), y.to(DEVICE)
                    out = model(x)
                    total += loss_fn(out, y).item() * len(x)
                    right += (out.argmax(1) == y).sum().item()
            val_loss, accuracy = total / len(valid), right / len(valid)
            log.writerow([epoch, f"{train_loss:.5f}", f"{val_loss:.5f}", f"{accuracy:.4f}"])
            f.flush()
            if val_loss < best:
                best = val_loss
                save_file(model.state_dict(), "{name}.safetensors")
            print(f"epoch {epoch:3}  train {train_loss:.4f}  val {val_loss:.4f}  acc {accuracy:.3f}")


if __name__ == "__main__":
    main()
