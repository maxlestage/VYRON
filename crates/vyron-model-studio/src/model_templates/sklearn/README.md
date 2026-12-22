# {name}

A text classifier with scikit-learn (TF-IDF and logistic regression): put your examples in
`data.csv` (a `text` column and a `label` column), then `pip install -r requirements.txt`
and `python train.py`. Cross-validation and a report per label are printed.

The model is saved with [skops](https://skops.readthedocs.io), which loads without running
code — a `.pkl` or `.joblib` file can run anything when it is loaded. VYRON's Model Studio
says which functions a pickle would call before you open it.
