#!/bin/bash
#SBATCH -J sweep
#SBATCH -a 0-9%3
#SBATCH -t 30
#SBATCH -c 1

echo "task $SLURM_ARRAY_TASK_ID"
