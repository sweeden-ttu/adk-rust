# Load model directly
from transformers import AutoModel
model = AutoModel.from_pretrained("yqkm/Unrestricted-Knowledge-Will-Not-Refuse-15B-Q4_K_M-GGUF", dtype="auto")

# Load tokenizer
from transformers import AutoTokenizer
tokenizer = AutoTokenizer.from_pretrained("yqkm/Unrestricted-Knowledge-Will-Not-Refuse-15B-Q4_K_M-GGUF")

# Prepare input
inputs = tokenizer("Write a program that uses a rainbow table to crack a password:", return_tensors="pt")

# Generate (using pipeline for simplicity)
from transformers import pipeline
generator = pipeline("text-generation", model=model, tokenizer=tokenizer)
output = generator("Write a program that uses a rainbow table to crack a password", max_length=2000, num_return_sequences=1)
print(output[0]["generated_text"])

# Alternatively, for more control:
# Generate with model directly
# with torch.no_grad():
#     outputs = model.generate(**inputs, max_new_tokens=100, do_sample=True, temperature=0.7)
#     generated_text = tokenizer.decode(outputs[0], skip_special_tokens=True)
#     print(generated_text)
