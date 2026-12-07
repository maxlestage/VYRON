"""A text classifier with scikit-learn: TF-IDF and logistic regression.

    pip install -r requirements.txt
    python train.py

data.csv holds one example a line, with its label. VYRON's Model Studio (Data
tab) checks it first: empty rows, duplicates, labels out of balance.
"""

import pandas as pd
from sklearn.feature_extraction.text import TfidfVectorizer
from sklearn.linear_model import LogisticRegression
from sklearn.metrics import classification_report
from sklearn.model_selection import cross_val_score, train_test_split
from sklearn.pipeline import make_pipeline
import skops.io as sio  # a format that loads without running code, unlike pickle


def main() -> None:
    df = pd.read_csv("data.csv").dropna()
    x, y = df["text"], df["label"]
    model = make_pipeline(
        TfidfVectorizer(ngram_range=(1, 2), sublinear_tf=True),
        LogisticRegression(max_iter=1000, class_weight="balanced"),
    )
    folds = min(5, y.value_counts().min())
    if folds >= 2:
        scores = cross_val_score(model, x, y, cv=folds)
        print(f"cross-validation: {scores.mean():.3f} ± {scores.std():.3f}")
    x_train, x_test, y_train, y_test = train_test_split(
        x, y, test_size=0.25, stratify=y, random_state=0
    )
    model.fit(x_train, y_train)
    print(classification_report(y_test, model.predict(x_test), zero_division=0))
    model.fit(x, y)
    sio.dump(model, "{name}.skops")
    print("Model written to {name}.skops")


if __name__ == "__main__":
    main()
