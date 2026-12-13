#!/bin/bash
#SBATCH -J sparse
#SBATCH --array=1,3,5-7
#SBATCH -o out/%x_%A_%a_%N.out
#SBATCH -e out/%x_%A_%a.err
#SBATCH -D work

echo "task $SLURM_ARRAY_TASK_ID"
