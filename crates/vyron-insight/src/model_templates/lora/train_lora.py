"""Fine-tunes a language model with LoRA on data/train.jsonl (conversations).

    pip install -r requirements.txt
    python train_lora.py                     # LoRA, weights in 16 bits
    python train_lora.py --qlora             # QLoRA, weights in 4 bits (Linux + NVIDIA)

The adapter is written to out/{name}/adapter; VYRON's Model Studio reads
out/{name}/checkpoint-*/trainer_state.json to draw the curves.
"""

import argparse

import torch
from datasets import load_dataset
from peft import LoraConfig
from transformers import AutoModelForCausalLM, AutoTokenizer, BitsAndBytesConfig
from trl import SFTConfig, SFTTrainer

BASE = "Qwen/Qwen3-0.6B"  # small enough to try on any machine; change at will
OUT = "out/{name}"


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--base", default=BASE)
    parser.add_argument("--qlora", action="store_true", help="load the base model in 4 bits")
    parser.add_argument("--epochs", type=float, default=3)
    parser.add_argument("--lr", type=float, default=2e-4)
    parser.add_argument("--rank", type=int, default=16)
    args = parser.parse_args()

    data = load_dataset(
        "json",
        data_files={"train": "data/train.jsonl", "validation": "data/valid.jsonl"},
    )

    quantization = None
    if args.qlora:
        quantization = BitsAndBytesConfig(
            load_in_4bit=True,
            bnb_4bit_quant_type="nf4",
            bnb_4bit_compute_dtype=torch.bfloat16,
        )
    tokenizer = AutoTokenizer.from_pretrained(args.base)
    model = AutoModelForCausalLM.from_pretrained(
        args.base,
        dtype="auto",
        quantization_config=quantization,
    )

    lora = LoraConfig(
        r=args.rank,
        lora_alpha=args.rank * 2,
        lora_dropout=0.05,
        target_modules="all-linear",
        task_type="CAUSAL_LM",
    )
    config = SFTConfig(
        output_dir=OUT,
        num_train_epochs=args.epochs,
        learning_rate=args.lr,
        per_device_train_batch_size=4,
        gradient_accumulation_steps=4,
        gradient_checkpointing=True,
        logging_steps=5,
        eval_strategy="steps",
        eval_steps=20,
        save_steps=20,
        save_total_limit=3,
        load_best_model_at_end=True,
        metric_for_best_model="eval_loss",
        report_to="none",
    )
    trainer = SFTTrainer(
        model=model,
        args=config,
        train_dataset=data["train"],
        eval_dataset=data["validation"],
        processing_class=tokenizer,
        peft_config=lora,
    )
    trainer.train()
    trainer.save_model(f"{OUT}/adapter")
    print(f"Adapter written to {OUT}/adapter")


if __name__ == "__main__":
    main()
