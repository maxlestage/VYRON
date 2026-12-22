# {name}

A language model fine-tuned with LoRA on your own conversations.

1. Put your examples in `data/train.jsonl` and a few others in `data/valid.jsonl`, one
   conversation a line: `{"messages": [{"role": "user", …}, {"role": "assistant", …}]}`.
   VYRON's Model Studio (*Data* tab) checks them first: broken lines, empty answers,
   duplicates, personal data, examples shared by both files.
2. `pip install -r requirements.txt`, then `python train_lora.py` (or `--qlora` to load the
   base model in 4 bits on an NVIDIA GPU). The *Memory* tab says whether it fits.
3. Follow the curves in the *Runs* tab (`out/{name}`): when the validation loss rises again,
   the best checkpoint is the one before.
