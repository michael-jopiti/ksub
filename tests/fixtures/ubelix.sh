#!/bin/bash
#SBATCH --mail-user=user@students.unibe.ch
#SBATCH --mail-type=end,fail
#SBATCH --job-name="train model"
#SBATCH --time=1-12:00:00
#SBATCH --mem-per-cpu=2G
#SBATCH --cpus-per-task=4
#SBATCH --partition=epyc2
#SBATCH --account=ws_example
#SBATCH --qos=job_cpu
#SBATCH --nodes=1
#SBATCH --ntasks=1
#SBATCH --output=train_%j.out   # per-job log
#SBATCH --export=MYVAR,OTHER=value$(x)

module load Python
cd "$SLURM_SUBMIT_DIR"
python train.py
