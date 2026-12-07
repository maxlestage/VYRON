# {name}

A neural network trained with PyTorch from scratch: `python train.py` (after
`pip install -r requirements.txt`). Replace `data()` with your own tensors and `Net` with
your architecture.

The best weights are saved as `{name}.safetensors` — numbers only, so loading them never
runs code, unlike a `.pt` pickle. The metrics of each epoch go to `runs/{name}/metrics.csv`:
open it in VYRON's Model Studio (*Runs* tab) to see the curves and when overfitting starts.
